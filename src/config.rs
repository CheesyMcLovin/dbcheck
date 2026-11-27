//! Config file format. Secrets are NEVER stored here — only the names of
//! environment variables that hold them.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub defaults: Defaults,
    #[serde(rename = "target", default)]
    pub targets: Vec<Target>,
}

#[derive(Debug, Deserialize)]
pub struct Defaults {
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            timeout_secs: default_timeout(),
        }
    }
}

fn default_timeout() -> u64 {
    10
}

/// `engine = "..."` in the TOML picks which variant is parsed.
#[derive(Debug, Deserialize)]
#[serde(tag = "engine", rename_all = "lowercase")]
pub enum Target {
    Mssql(MssqlTarget),
    Mongodb(MongoTarget),
}

impl Target {
    pub fn name(&self) -> &str {
        match self {
            Target::Mssql(t) => &t.name,
            Target::Mongodb(t) => &t.name,
        }
    }
    pub fn engine_label(&self) -> &'static str {
        match self {
            Target::Mssql(_) => "SQL Server",
            Target::Mongodb(_) => "MongoDB",
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct MssqlTarget {
    pub name: String,
    pub host: String,
    #[serde(default = "default_mssql_port")]
    pub port: u16,
    pub user_env: String,
    pub pass_env: String,
    /// Accept self-signed certs (dev boxes). Keep false in prod.
    #[serde(default)]
    pub trust_cert: bool,
    /// Warn if a database's last FULL backup is older than this.
    #[serde(default = "default_backup_warn")]
    pub backup_warn_hours: i64,
    /// Fail if older than this (or never backed up).
    #[serde(default = "default_backup_fail")]
    pub backup_fail_hours: i64,
}

fn default_mssql_port() -> u16 {
    1433
}
fn default_backup_warn() -> i64 {
    26
}
fn default_backup_fail() -> i64 {
    50
}

#[derive(Debug, Deserialize)]
pub struct MongoTarget {
    pub name: String,
    /// Env var holding the full connection string (it contains the password).
    pub uri_env: String,
    #[serde(default = "default_lag_warn")]
    pub lag_warn_secs: i64,
    #[serde(default = "default_lag_fail")]
    pub lag_fail_secs: i64,
}

fn default_lag_warn() -> i64 {
    30
}
fn default_lag_fail() -> i64 {
    300
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let cfg: Config = toml::from_str(&text).context("invalid TOML")?;

        if cfg.targets.is_empty() {
            bail!("no [[target]] entries found");
        }
        let mut seen = std::collections::HashSet::new();
        for t in &cfg.targets {
            if !seen.insert(t.name()) {
                bail!("duplicate target name: {}", t.name());
            }
        }
        Ok(cfg)
    }
}

/// Read a secret from the environment with a helpful error.
pub fn env_secret(var: &str) -> Result<String> {
    std::env::var(var).with_context(|| format!("environment variable {var} is not set"))
}
