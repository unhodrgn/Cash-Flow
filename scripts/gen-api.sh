#!/usr/bin/env bash
# Regenerate the TypeScript API client types from the backend's OpenAPI document.
set -euo pipefail
cd "$(dirname "$0")/.."

out=frontend/src/lib/api/openapi.json
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
# Write to a temp file first so a failed cargo build never leaves an empty openapi.json.
cargo run --quiet --manifest-path backend/Cargo.toml --bin export_openapi > "$tmp"
chmod 644 "$tmp"
mv "$tmp" "$out"
# openapi-typescript needs the TypeScript 5 JS API, which TypeScript 7 (the app's compiler) no longer
# ships, so it lives in its own package with its own lockfile.
pnpm --dir scripts/openapi-gen install --frozen-lockfile --silent
pnpm --dir scripts/openapi-gen exec openapi-typescript \
  ../../frontend/src/lib/api/openapi.json -o ../../frontend/src/lib/api/schema.d.ts
