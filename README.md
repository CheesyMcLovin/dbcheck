# dbcheck

A single-binary health checker for **SQL Server** and **MongoDB**, written in Rust.

Copy one file to a jump host, point it at a config, and get a status report for every
instance in seconds. No runtime, no virtualenv, no agent to install.

Example output (illustrative hostnames):

```
$ dbcheck run --config prod.toml
╭──────────────┬────────────┬────────┬─────────┬───────────────────────────────────────╮
│ TARGET       ┆ ENGINE     ┆ STATUS ┆ LATENCY ┆ NOTES                                │
╞══════════════╪════════════╪════════╪═════════╪═══════════════════════════════════════╡
│ mssql-fin-01 ┆ SQL Server ┆ OK     ┆ 18ms    ┆ 6 database(s) online, backups current │
│ mssql-fin-02 ┆ SQL Server ┆ WARN   ┆ 22ms    ┆ SalesDB: last full backup 31h ago    │
│ mongo-rs-01  ┆ MongoDB    ┆ FAIL   ┆ 9ms     ┆ mongo-b:27017: 412s behind primary   │
╰──────────────┴────────────┴────────┴─────────┴──────────────────────────────────────╯

3 target(s): 1 ok, 1 warning(s), 1 failed
```

## What it checks

| Engine | Check | Result |
|---|---|---|
| SQL Server | Connect + `SELECT 1` | latency, or FAIL if unreachable |
| SQL Server | Databases not `ONLINE` (SUSPECT, RECOVERING, OFFLINE…) | FAIL |
| SQL Server | Hours since last **full** backup per database (`msdb.dbo.backupset`) | WARN / FAIL by threshold; FAIL if never backed up |
| MongoDB | `ping` | latency, or FAIL if unreachable |
| MongoDB | Replica set has a PRIMARY | FAIL if not |
| MongoDB | Members in unhealthy states (RECOVERING, DOWN, ROLLBACK…) | FAIL |
| MongoDB | Secondary replication lag | WARN / FAIL by threshold |

All targets are checked **concurrently** (Tokio), each with its own timeout, so one dead
server never holds up the report.

## Usage

```bash
dbcheck validate --config targets.toml     # parse config, no connections
dbcheck run --config targets.toml          # table output
dbcheck run --config targets.toml --json   # JSON for scripts and dashboards
dbcheck run --config targets.toml --only mssql-fin-02
```

### Exit codes (for cron, Jenkins, Nagios/Zabbix, Control-M)

| Code | Meaning |
|---|---|
| 0 | everything OK |
| 1 | at least one WARN |
| 2 | at least one FAIL |
| 3 | config error |

## Configuration

Credentials are **never** written in the config. It only names the environment variables
that hold them, so the file is safe to commit.

```toml
[defaults]
timeout_secs = 10

[[target]]
name = "mssql-fin-01"
engine = "mssql"
host = "10.0.1.21"
user_env = "MSSQL_USER"
pass_env = "MSSQL_PASS"
backup_warn_hours = 26     # default 26
backup_fail_hours = 50     # default 50

[[target]]
name = "mongo-rs-01"
engine = "mongodb"
uri_env = "MONGO_URI"
lag_warn_secs = 30         # default 30
lag_fail_secs = 300        # default 300
```

Use a **read-only** monitoring login. SQL Server needs `VIEW SERVER STATE` and read access to
`msdb`; MongoDB needs the `clusterMonitor` role.

## Try it locally

Requires Docker and Rust.

```bash
docker compose up -d --wait
./scripts/demo.sh            # fresh SQL Server has no backups -> FAIL (expected)
./scripts/demo.sh --backup   # takes full backups -> everything OK
```

## Design

```
src/
├── main.rs          CLI (clap), concurrent runner, exit codes
├── check.rs         HealthCheck trait + CheckResult / Status
├── config.rs        TOML parsing and validation (serde)
├── report.rs        table and JSON output
└── engines/
    ├── mssql.rs     tiberius (pure-Rust TDS driver)
    └── mongo.rs     official mongodb driver
```

Each engine implements one trait:

```rust
#[async_trait]
pub trait HealthCheck: Send + Sync {
    fn name(&self) -> &str;
    fn engine(&self) -> &str;
    async fn check(&self) -> CheckResult;   // never panics; errors become FAIL
}
```

Threshold logic lives in small pure functions (`backup_status`, `lag_status`) so it is unit
tested without a database. CI runs fmt, clippy (`-D warnings`) and unit tests, then
integration tests against real SQL Server and MongoDB containers.

### Adding an engine (e.g. Oracle, Cassandra)

1. Add a variant to `config::Target`
2. Create `src/engines/<engine>.rs` implementing `HealthCheck`
3. Add one match arm in `engines::build`

## Roadmap

- [ ] Oracle (`oracle` crate): tablespace usage, RMAN job status
- [ ] Cassandra (`scylla` crate): node status, pending compactions
- [ ] SQL Server: blocking sessions, Agent job failures, log space
- [ ] `--watch` mode and Teams/Slack webhook alerts

## License

MIT
