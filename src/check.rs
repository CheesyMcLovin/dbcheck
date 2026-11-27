//! The shared contract every database engine implements.

use async_trait::async_trait;
use serde::Serialize;

/// Ordered so that `max()` gives the worst status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Serialize)]
pub struct CheckResult {
    pub target: String,
    pub engine: String,
    pub status: Status,
    pub latency_ms: Option<u128>,
    pub notes: Vec<String>,
}

impl CheckResult {
    pub fn new(target: &str, engine: &str) -> Self {
        Self {
            target: target.to_string(),
            engine: engine.to_string(),
            status: Status::Ok,
            latency_ms: None,
            notes: Vec::new(),
        }
    }

    pub fn fail(target: &str, engine: &str, msg: impl Into<String>) -> Self {
        let mut r = Self::new(target, engine);
        r.status = Status::Fail;
        r.notes.push(msg.into());
        r
    }

    /// Record a finding and raise the overall status if this one is worse.
    pub fn add(&mut self, status: Status, note: impl Into<String>) {
        self.status = self.status.max(status);
        self.notes.push(note.into());
    }
}

/// Implement this for each database engine.
#[async_trait]
pub trait HealthCheck: Send + Sync {
    fn name(&self) -> &str;
    fn engine(&self) -> &str;
    /// Must never panic: turn every error into a `Fail` result instead.
    async fn check(&self) -> CheckResult;
}
