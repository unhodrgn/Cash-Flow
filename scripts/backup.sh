#!/usr/bin/env bash
# Encrypted PostgreSQL backup (custom format, preserving grants/RLS).
# Refuses to run unless AGE_RECIPIENT or GPG_RECIPIENT is set.
#
# Usage:
#   AGE_RECIPIENT=age1... ./scripts/backup.sh
#   GPG_RECIPIENT=backup@example.com ./scripts/backup.sh
#
# Optional env vars:
#   BACKUP_DIR=./backups
#   BACKUP_REMOTE=oci:cashflow-backups   (uploads with rclone if set)
#   KEEP_DAYS=14
#   POSTGRES_USER=cashflow
#   POSTGRES_DB=cashflow
#   COMPOSE_FILE=docker-compose.prod.yml
#   DB_CONTAINER=<name>                  (uses docker exec instead of docker compose exec)
set -euo pipefail
umask 077

POSTGRES_USER="${POSTGRES_USER:-cashflow}"
POSTGRES_DB="${POSTGRES_DB:-cashflow}"
BACKUP_DIR="${BACKUP_DIR:-./backups}"
KEEP_DAYS="${KEEP_DAYS:-14}"
COMPOSE_FILE="${COMPOSE_FILE:-docker-compose.prod.yml}"

if [[ -n "${AGE_RECIPIENT:-}" && -n "${GPG_RECIPIENT:-}" ]]; then
  echo "error: set only one of AGE_RECIPIENT or GPG_RECIPIENT" >&2
  exit 1
elif [[ -n "${AGE_RECIPIENT:-}" ]]; then
  ext="age"
  encrypt_cmd=(age -r "$AGE_RECIPIENT")
elif [[ -n "${GPG_RECIPIENT:-}" ]]; then
  ext="gpg"
  encrypt_cmd=(gpg --batch --yes --trust-model always --encrypt -r "$GPG_RECIPIENT")
else
  echo "error: refusing unencrypted backup; set AGE_RECIPIENT or GPG_RECIPIENT" >&2
  exit 1
fi

mkdir -p "$BACKUP_DIR"
timestamp="$(date -u +%Y%m%dT%H%M%SZ)"
out="${BACKUP_DIR}/cashflow-${timestamp}.dump.${ext}"
tmp="${out}.tmp"

cleanup() {
  rm -f "$tmp"
}
trap cleanup EXIT

db_dump() {
  if [[ -n "${DB_CONTAINER:-}" ]]; then
    docker exec -i "$DB_CONTAINER" pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" --format=custom --no-owner
  else
    docker compose -f "$COMPOSE_FILE" exec -T db pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" --format=custom --no-owner
  fi
}

db_dump | "${encrypt_cmd[@]}" > "$tmp"
mv "$tmp" "$out"

find "$BACKUP_DIR" -maxdepth 1 -type f \
  \( -name 'cashflow-*.dump.age' -o -name 'cashflow-*.dump.gpg' \) \
  -mtime "+${KEEP_DAYS}" -delete

if [[ -n "${BACKUP_REMOTE:-}" ]]; then
  rclone copy "$out" "$BACKUP_REMOTE"
fi

echo "$out"
