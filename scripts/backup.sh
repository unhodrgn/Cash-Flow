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
#   COMPOSE_FILE=docker-compose.prod.yml
#   ENV_FILE=.env.prod                   (passed to docker compose when it exists)
#   COMPOSE_PROJECT_NAME=<project>       (optional docker compose -p override)
#   DB_CONTAINER=<name>                  (uses docker exec instead of docker compose exec)
set -euo pipefail
umask 077

BACKUP_DIR="${BACKUP_DIR:-./backups}"
KEEP_DAYS="${KEEP_DAYS:-14}"
COMPOSE_FILE="${COMPOSE_FILE:-docker-compose.prod.yml}"
ENV_FILE="${ENV_FILE:-.env.prod}"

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
    docker exec -i "$DB_CONTAINER" sh -c 'pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" --format=custom --no-owner'
  else
    local compose_args=(-f "$COMPOSE_FILE")
    if [[ -n "${COMPOSE_PROJECT_NAME:-}" ]]; then
      compose_args+=(-p "$COMPOSE_PROJECT_NAME")
    fi
    if [[ -f "$ENV_FILE" ]]; then
      compose_args+=(--env-file "$ENV_FILE")
    fi
    docker compose "${compose_args[@]}" exec -T db sh -c 'pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" --format=custom --no-owner'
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
