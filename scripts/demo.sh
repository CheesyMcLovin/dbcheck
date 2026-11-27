#!/usr/bin/env bash
# Runs dbcheck against the docker-compose databases.
#   ./scripts/demo.sh           -> fresh containers: backups missing, so SQL Server FAILs (on purpose)
#   ./scripts/demo.sh --backup  -> takes full backups first, then SQL Server goes OK
set -euo pipefail
cd "$(dirname "$0")/.."

export MSSQL_USER=sa
export MSSQL_PASS='DbCheck_Dev_123!'
export MONGO_URI='mongodb://localhost:27017/?directConnection=true'

if [[ "${1:-}" == "--backup" ]]; then
  echo "Taking full backups inside the SQL Server container..."
  for db in master msdb; do
    docker compose exec -T mssql /opt/mssql-tools18/bin/sqlcmd -C -S localhost -U sa -P "$MSSQL_PASS" \
      -Q "BACKUP DATABASE [$db] TO DISK = '/var/opt/mssql/data/$db.bak' WITH INIT" >/dev/null
  done
fi

cargo run --release --quiet -- run --config examples/targets.toml || echo "(exit code $?)"
