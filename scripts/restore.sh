#!/usr/bin/env bash
# Decrypts and restores a backup created by scripts/backup.sh.
# Streams directly into pg_restore so no plaintext dump touches disk.
#
# Usage:
#   CONFIRM_RESTORE=yes AGE_IDENTITY=/path/to/key.txt ./scripts/restore.sh backups/cashflow-....dump.age
#   CONFIRM_RESTORE=yes ./scripts/restore.sh backups/cashflow-....dump.gpg
#
# Optional env vars:
#   COMPOSE_FILE=docker-compose.prod.yml
#   ENV_FILE=.env.prod                   (passed to docker compose when it exists)
#   COMPOSE_PROJECT_NAME=<project>       (optional docker compose -p override)
#   DB_CONTAINER=<name>                  (uses docker exec instead of docker compose exec)
set -euo pipefail
umask 077

if [[ "${CONFIRM_RESTORE:-}" != "yes" ]]; then
  echo "error: set CONFIRM_RESTORE=yes to confirm restoring into the database" >&2
  exit 1
fi

if [[ $# -ne 1 ]]; then
  echo "usage: CONFIRM_RESTORE=yes $0 <backup.dump.age|backup.dump.gpg>" >&2
  exit 1
fi

file="$1"
if [[ ! -f "$file" ]]; then
  echo "error: backup file not found: $file" >&2
  exit 1
fi

COMPOSE_FILE="${COMPOSE_FILE:-docker-compose.prod.yml}"
ENV_FILE="${ENV_FILE:-.env.prod}"

case "$file" in
  *.age)
    if [[ -z "${AGE_IDENTITY:-}" ]]; then
      echo "error: AGE_IDENTITY must be set to decrypt .age backups" >&2
      exit 1
    fi
    decrypt_cmd=(age -d -i "$AGE_IDENTITY" "$file")
    ;;
  *.gpg)
    decrypt_cmd=(gpg --batch --yes --decrypt "$file")
    ;;
  *)
    echo "error: unsupported backup extension (expected .age or .gpg): $file" >&2
    exit 1
    ;;
esac

db_restore() {
  if [[ -n "${DB_CONTAINER:-}" ]]; then
    docker exec -i "$DB_CONTAINER" sh -c 'pg_restore -U "$POSTGRES_USER" -d "$POSTGRES_DB" --clean --if-exists --no-owner --exit-on-error'
  else
    local compose_args=(-f "$COMPOSE_FILE")
    if [[ -n "${COMPOSE_PROJECT_NAME:-}" ]]; then
      compose_args+=(-p "$COMPOSE_PROJECT_NAME")
    fi
    if [[ -f "$ENV_FILE" ]]; then
      compose_args+=(--env-file "$ENV_FILE")
    fi
    docker compose "${compose_args[@]}" exec -T db sh -c 'pg_restore -U "$POSTGRES_USER" -d "$POSTGRES_DB" --clean --if-exists --no-owner --exit-on-error'
  fi
}

"${decrypt_cmd[@]}" | db_restore
