//! SQL Server checks via `tiberius` (pure-Rust TDS driver).
//!
//! Checks:
//!   1. connect + `SELECT 1` latency
//!   2. any database not ONLINE  -> FAIL
//!   3. hours since last FULL backup per user database -> WARN / FAIL

use std::time::Instant;

use anyhow::Result;
use async_trait::async_trait;
use tiberius::{AuthMethod, Client, Config};
use tokio::net::TcpStream;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

use crate::check::{CheckResult, HealthCheck, Status};
use crate::config::{MssqlTarget, env_secret};

const ENGINE: &str = "SQL Server";

/// Databases not ONLINE (RECOVERING, SUSPECT, OFFLINE, ...).
const SQL_DB_STATE: &str = "
SELECT name, state_desc
FROM sys.databases
WHERE state_desc <> 'ONLINE'";

/// Hours since the last full backup for every user database.
/// NULL hours = never backed up. tempdb/model are skipped.
const SQL_LAST_BACKUP: &str = "
SELECT d.name,
       DATEDIFF(HOUR, MAX(b.backup_finish_date), GETDATE()) AS hours_ago
FROM sys.databases d
LEFT JOIN msdb.dbo.backupset b
       ON b.database_name = d.name AND b.type = 'D'
WHERE d.name NOT IN ('tempdb', 'model')
GROUP BY d.name";

pub struct Mssql {
    t: MssqlTarget,
}

impl Mssql {
    pub fn new(t: MssqlTarget) -> Self {
        Self { t }
    }

    async fn connect(&self) -> Result<Client<Compat<TcpStream>>> {
        let mut cfg = Config::new();
        cfg.host(&self.t.host);
        cfg.port(self.t.port);
        cfg.authentication(AuthMethod::sql_server(
            env_secret(&self.t.user_env)?,
            env_secret(&self.t.pass_env)?,
        ));
        if self.t.trust_cert {
            cfg.trust_cert();
        }
        let tcp = TcpStream::connect(cfg.get_addr()).await?;
        tcp.set_nodelay(true)?;
        Ok(Client::connect(cfg, tcp.compat_write()).await?)
    }

    async fn run(&self, res: &mut CheckResult) -> Result<()> {
        let start = Instant::now();
        let mut client = self.connect().await?;
        client
            .simple_query("SELECT 1")
            .await?
            .into_results()
            .await?;
        res.latency_ms = Some(start.elapsed().as_millis());

        // Database state
        let rows = client
            .simple_query(SQL_DB_STATE)
            .await?
            .into_first_result()
            .await?;
        for row in rows {
            let name: &str = row.get(0).unwrap_or("?");
            let state: &str = row.get(1).unwrap_or("?");
            res.add(Status::Fail, format!("{name} is {state}"));
        }

        // Backups
        let rows = client
            .simple_query(SQL_LAST_BACKUP)
            .await?
            .into_first_result()
            .await?;
        let mut checked = 0;
        for row in rows {
            let name: &str = row.get(0).unwrap_or("?");
            let hours: Option<i32> = row.get(1);
            checked += 1;
            let (status, note) = backup_status(
                name,
                hours.map(i64::from),
                self.t.backup_warn_hours,
                self.t.backup_fail_hours,
            );
            if status != Status::Ok {
                res.add(status, note);
            }
        }
        if res.status == Status::Ok {
            res.notes
                .push(format!("{checked} database(s) online, backups current"));
        }
        Ok(())
    }
}

/// Pure function so it can be unit-tested without a server.
pub fn backup_status(db: &str, hours_ago: Option<i64>, warn: i64, fail: i64) -> (Status, String) {
    match hours_ago {
        None => (Status::Fail, format!("{db}: no full backup on record")),
        Some(h) if h >= fail => (Status::Fail, format!("{db}: last full backup {h}h ago")),
        Some(h) if h >= warn => (Status::Warn, format!("{db}: last full backup {h}h ago")),
        Some(h) => (Status::Ok, format!("{db}: backup {h}h ago")),
    }
}

#[async_trait]
impl HealthCheck for Mssql {
    fn name(&self) -> &str {
        &self.t.name
    }
    fn engine(&self) -> &str {
        ENGINE
    }
    async fn check(&self) -> CheckResult {
        let mut res = CheckResult::new(&self.t.name, ENGINE);
        if let Err(e) = self.run(&mut res).await {
            res.add(Status::Fail, format!("{e:#}"));
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_backed_up_is_fail() {
        assert_eq!(backup_status("db", None, 26, 50).0, Status::Fail);
    }

    #[test]
    fn thresholds() {
        assert_eq!(backup_status("db", Some(5), 26, 50).0, Status::Ok);
        assert_eq!(backup_status("db", Some(26), 26, 50).0, Status::Warn);
        assert_eq!(backup_status("db", Some(49), 26, 50).0, Status::Warn);
        assert_eq!(backup_status("db", Some(50), 26, 50).0, Status::Fail);
    }
}
