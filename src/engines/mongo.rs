//! MongoDB checks via the official `mongodb` driver.
//!
//! Checks:
//!   1. `ping` latency
//!   2. replica set: members not PRIMARY/SECONDARY/ARBITER -> FAIL
//!   3. replica set: secondary lag behind primary -> WARN / FAIL
//!
//! Standalone servers just get the ping check.

use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use mongodb::Client;
use mongodb::bson::{Document, doc};
use mongodb::options::ClientOptions;

use crate::check::{CheckResult, HealthCheck, Status};
use crate::config::{MongoTarget, env_secret};

const ENGINE: &str = "MongoDB";

pub struct Mongo {
    t: MongoTarget,
}

impl Mongo {
    pub fn new(t: MongoTarget) -> Self {
        Self { t }
    }

    async fn run(&self, res: &mut CheckResult) -> Result<()> {
        let uri = env_secret(&self.t.uri_env)?;
        let mut opts = ClientOptions::parse(&uri).await?;
        // Fail fast instead of the driver's default 30s server selection.
        opts.server_selection_timeout = Some(Duration::from_secs(5));
        opts.app_name = Some("dbcheck".into());
        let client = Client::with_options(opts)?;
        let admin = client.database("admin");

        let start = Instant::now();
        admin.run_command(doc! { "ping": 1 }).await?;
        res.latency_ms = Some(start.elapsed().as_millis());

        match admin.run_command(doc! { "replSetGetStatus": 1 }).await {
            Ok(status) => self.check_replset(&status, res)?,
            Err(e) if e.to_string().contains("not running with --replSet") => {
                res.notes.push("standalone (no replica set)".into());
            }
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    fn check_replset(&self, status: &Document, res: &mut CheckResult) -> Result<()> {
        let set = status.get_str("set").unwrap_or("?");
        let members = status
            .get_array("members")
            .map_err(|_| anyhow!("replSetGetStatus returned no members"))?;

        let members: Vec<Member> = members
            .iter()
            .filter_map(|m| m.as_document())
            .map(Member::from_doc)
            .collect();

        let primary_optime = members
            .iter()
            .find(|m| m.state == "PRIMARY")
            .map(|m| m.optime_ms);

        let Some(primary_ms) = primary_optime else {
            res.add(Status::Fail, format!("replica set {set}: no PRIMARY"));
            return Ok(());
        };

        for m in &members {
            match m.state.as_str() {
                "PRIMARY" | "ARBITER" => {}
                "SECONDARY" => {
                    let lag = (primary_ms - m.optime_ms) / 1000;
                    let (st, note) =
                        lag_status(&m.name, lag, self.t.lag_warn_secs, self.t.lag_fail_secs);
                    if st != Status::Ok {
                        res.add(st, note);
                    }
                }
                other => res.add(Status::Fail, format!("{}: state {other}", m.name)),
            }
        }
        if res.status == Status::Ok {
            res.notes.push(format!(
                "replica set {set}: {} member(s) healthy",
                members.len()
            ));
        }
        Ok(())
    }
}

struct Member {
    name: String,
    state: String,
    optime_ms: i64,
}

impl Member {
    fn from_doc(d: &Document) -> Self {
        Self {
            name: d.get_str("name").unwrap_or("?").to_string(),
            state: d.get_str("stateStr").unwrap_or("UNKNOWN").to_string(),
            optime_ms: d
                .get_datetime("optimeDate")
                .map(|dt| dt.timestamp_millis())
                .unwrap_or(0),
        }
    }
}

/// Pure function so it can be unit-tested without a server.
pub fn lag_status(member: &str, lag_secs: i64, warn: i64, fail: i64) -> (Status, String) {
    let note = format!("{member}: {lag_secs}s behind primary");
    if lag_secs >= fail {
        (Status::Fail, note)
    } else if lag_secs >= warn {
        (Status::Warn, note)
    } else {
        (Status::Ok, note)
    }
}

/// The driver's server-selection errors dump the whole topology; keep the useful bit.
fn short_error(msg: &str) -> String {
    if msg.contains("Server selection timeout") {
        if let Some(i) = msg.find("I/O error: ") {
            let rest = &msg[i + "I/O error: ".len()..];
            let end = rest.find(", labels").unwrap_or(rest.len());
            return format!("cannot reach server: {}", &rest[..end]);
        }
        return "cannot reach server (server selection timed out)".into();
    }
    msg.to_string()
}

#[async_trait]
impl HealthCheck for Mongo {
    fn name(&self) -> &str {
        &self.t.name
    }
    fn engine(&self) -> &str {
        ENGINE
    }
    async fn check(&self) -> CheckResult {
        let mut res = CheckResult::new(&self.t.name, ENGINE);
        if let Err(e) = self.run(&mut res).await {
            res.add(Status::Fail, short_error(&format!("{e:#}")));
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_selection_errors() {
        let raw = "Kind: Server selection timeout: ... Error: Kind: I/O error: Connection refused (os error 111), labels: {}";
        assert_eq!(
            short_error(raw),
            "cannot reach server: Connection refused (os error 111)"
        );
    }

    #[test]
    fn lag_thresholds() {
        assert_eq!(lag_status("m", 0, 30, 300).0, Status::Ok);
        assert_eq!(lag_status("m", 30, 30, 300).0, Status::Warn);
        assert_eq!(lag_status("m", 300, 30, 300).0, Status::Fail);
    }

    #[test]
    fn replset_without_primary_fails() {
        let t = MongoTarget {
            name: "x".into(),
            uri_env: "X".into(),
            lag_warn_secs: 30,
            lag_fail_secs: 300,
        };
        let status = doc! {
            "set": "rs0",
            "members": [ { "name": "a:27017", "stateStr": "SECONDARY" } ]
        };
        let mut res = CheckResult::new("x", ENGINE);
        Mongo::new(t).check_replset(&status, &mut res).unwrap();
        assert_eq!(res.status, Status::Fail);
    }
}
