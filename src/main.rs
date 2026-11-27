//! dbcheck — one binary that health-checks all your database instances.
//!
//!   dbcheck run --config targets.toml            # pretty table
//!   dbcheck run --config targets.toml --json     # for scripts / alerting
//!   dbcheck run --config targets.toml --only mssql-dev
//!   dbcheck validate --config targets.toml       # check the config file only
//!
//! Exit codes: 0 = all OK, 1 = at least one WARN, 2 = at least one FAIL, 3 = config error.

mod check;
mod config;
mod engines;
mod report;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};
use futures::future::join_all;

use check::{CheckResult, HealthCheck, Status};
use config::Config;

#[derive(Parser)]
#[command(
    name = "dbcheck",
    version,
    about = "Health checks for SQL Server, MongoDB and more"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run health checks against every target in the config
    Run {
        /// Path to the TOML config file
        #[arg(short, long, default_value = "targets.toml")]
        config: PathBuf,
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
        /// Only check targets with these names (repeatable)
        #[arg(long)]
        only: Vec<String>,
    },
    /// Parse the config file and list targets without connecting
    Validate {
        #[arg(short, long, default_value = "targets.toml")]
        config: PathBuf,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();

    match cli.command {
        Command::Validate { config } => match Config::load(&config) {
            Ok(cfg) => {
                println!("Config OK: {} target(s)", cfg.targets.len());
                for t in &cfg.targets {
                    println!("  - {:<20} {}", t.name(), t.engine_label());
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("Config error: {e:#}");
                ExitCode::from(3)
            }
        },

        Command::Run { config, json, only } => {
            let cfg = match Config::load(&config) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("Config error: {e:#}");
                    return ExitCode::from(3);
                }
            };

            let timeout = Duration::from_secs(cfg.defaults.timeout_secs);
            let checks: Vec<Box<dyn HealthCheck>> = cfg
                .targets
                .into_iter()
                .filter(|t| only.is_empty() || only.iter().any(|n| n == t.name()))
                .map(|t| engines::build(t, &cfg.defaults))
                .collect();

            if checks.is_empty() {
                eprintln!("No targets matched.");
                return ExitCode::from(3);
            }

            // Run every check at the same time; each one gets its own timeout,
            // so one dead server can't hold up the rest.
            let results: Vec<CheckResult> = join_all(checks.iter().map(|c| async move {
                match tokio::time::timeout(timeout, c.check()).await {
                    Ok(r) => r,
                    Err(_) => CheckResult::fail(
                        c.name(),
                        c.engine(),
                        format!("timed out after {}s", timeout.as_secs()),
                    ),
                }
            }))
            .await;

            if json {
                report::print_json(&results);
            } else {
                report::print_table(&results);
            }

            let worst = results.iter().map(|r| r.status).max().unwrap_or(Status::Ok);
            match worst {
                Status::Ok => ExitCode::SUCCESS,
                Status::Warn => ExitCode::from(1),
                Status::Fail => ExitCode::from(2),
            }
        }
    }
}
