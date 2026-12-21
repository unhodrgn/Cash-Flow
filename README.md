# Cash Flow

[![CI](https://github.com/unhodrgn/Cash-Flow/actions/workflows/ci.yml/badge.svg)](https://github.com/unhodrgn/Cash-Flow/actions/workflows/ci.yml)

A multi-currency personal finance app for friends who live across currencies (KRW, VND, CNY, USD). Record a spending event in a few seconds on your phone, then see where your money went (consumption by category), how cash actually moved and carries over month to month (cash flow), and what you own, are owed and owe (balance sheet / net worth). The core promise: one entry, recorded once, is used correctly by every report.

## Docs

- [Design document](docs/2026-12-21-cashflow-design.md)
- [Plans](docs/plans/)
- [Spec](docs/spec/) (Chinese original and Vietnamese translation)
- [Scenarios](docs/scenarios/) (golden test cases; start from `TEMPLATE.yaml`)
- [Decisions](docs/decisions/)

## Layout

```
backend/    Rust API (src/, migrations/, tests/)
frontend/   PWA (created in step 1 task 3)
docs/       design, plans, spec, scenarios, decisions
scripts/    helper scripts
```

## Local development

Requirements:

- Docker with Compose
- Rust (via [rustup](https://rustup.rs))
- sqlx-cli
- Node and pnpm

Start the database:

```sh
cp .env.example .env
docker compose up -d db
docker compose ps
```

Run and test the backend (from `backend/`, with the database running):

```sh
cargo sqlx migrate run                       # apply migrations
../scripts/dev-db-app-role.sh                 # once: give the cashflow_app role a local login
cargo run                                    # API on http://127.0.0.1:8080
curl -s localhost:8080/api/v1/health         # {"status":"ok","database":"ok"}
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --all --check
cargo sqlx prepare                           # after changing any SQL query; commit backend/.sqlx/
```

Run and test the frontend (from `frontend/`):

```sh
pnpm install
pnpm dev                                     # http://localhost:5173, proxies /api to the backend on :8080
pnpm typecheck
pnpm lint
pnpm test
pnpm build
pnpm api:generate                            # after changing the API; commit frontend/src/lib/api/
```

## CI

[`.github/workflows/ci.yml`](.github/workflows/ci.yml) runs on every push to `main` and on every pull request:

- **backend**: `cargo fmt --check`, migrations against Postgres 18, `cargo sqlx prepare --check` (committed `backend/.sqlx/` is current), `cargo clippy -D warnings`, `cargo test`.
- **frontend**: `pnpm install --frozen-lockfile`, `typecheck`, `lint`, `test`, `build`.
- **api-drift**: regenerates the API client with `./scripts/gen-api.sh` and fails if `frontend/src/lib/api/` differs from what is committed. Fix: run the script and commit the result.
