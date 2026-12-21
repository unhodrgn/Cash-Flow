#!/usr/bin/env bash
# Local only: give the cashflow_app role a login. Production sets its own password.
# Run once after `cargo sqlx migrate run` (migrations create the role without a password).
set -euo pipefail
cd "$(dirname "$0")/.."
docker compose exec -T db psql -U cashflow -d cashflow -v ON_ERROR_STOP=1 \
  -c "ALTER ROLE cashflow_app LOGIN PASSWORD 'cashflow_app'"
