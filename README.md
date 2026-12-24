# Cash Flow

[![CI](https://github.com/unhodrgn/Cash-Flow/actions/workflows/ci.yml/badge.svg)](https://github.com/unhodrgn/Cash-Flow/actions/workflows/ci.yml)

A multi-currency personal finance app for friends who live across currencies (KRW, VND, CNY, USD). Record a spending event in a few seconds on your phone, then see where your money went (consumption by category), how cash actually moved and carries over month to month (cash flow), and what you own, are owed and owe (balance sheet / net worth). The core promise: one entry, recorded once, is used correctly by every report.

What works today: invite-only or public accounts (`APP_SIGNUP_MODE=invite_only|public`) with optional Resend email verification and password reset; bank, cash, card, loan and deposit accounts in four currencies; people and categories; every kind of entry (expenses, income, transfers, shared bills, lending and borrowing, card payments, refunds, deposits, currency exchange) recorded, edited and deleted from a phone-sized screen; a list of entries that still need a category; hybrid natural-language quick entry (local parser with optional OpenAI-compatible AI provider) and ephemeral receipt OCR photo prefill (never stored on disk or DB); consenting friend-to-friend counterparty links and an approval inbox for shared splits; three reports, each currency on its own and with a converted total in your base currency: the monthly cash-flow table (with the effect of exchange rates), spending by category and net worth on any date; cash-flow and spending amounts open the entries behind them; monthly category budgets, recurring bills, in-app notifications, and a forward-looking forecast calendar with planned cash items; daily exchange rates (ExchangeRate-API) with your own overrides; a suggested received amount when recording a currency exchange (filled only when you tap to use it); a public privacy notice (`/privacy`); JSON backup export (without daily exchange rates) and idempotent JSON re-import; read-only CSV export; permanent account deletion; an installable PWA (online-first, service worker never caches `/api/*`); Playwright end-to-end tests; and production Compose/Caddy configs with encrypted backup and restore scripts.

## Layout

```
backend/    Rust API (src/, migrations/, tests/)
frontend/   React + Vite + TypeScript PWA (src/, public/, e2e/)
scripts/    helper scripts (dev role, OpenAPI gen, encrypted backup/restore)
```

## Run the whole app

With only Docker (Compose included), from the repository root:

```sh
docker compose up -d --build --wait          # database, API and frontend; the first build takes a few minutes
docker compose exec backend create_invite    # prints a sign-up link; sign-up is invite-only
```

The app is on <http://localhost:5173>. Run the first command again after a code change. `docker compose down` stops everything and keeps the data, which is the same database that local development uses.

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

If the whole app is running, stop its other parts first, because `pnpm dev` uses the same port: `docker compose stop frontend backend`.

Run and test the backend (from `backend/`, with the database running):

```sh
cargo sqlx migrate run                       # apply migrations
../scripts/dev-db-app-role.sh                # once: give the cashflow_app role a local login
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

Run the Playwright critical-path E2E test (against a running Postgres 18 test DB with `cashflow_app` role; defaults to `127.0.0.1:5433`, override via `E2E_DATABASE_URL` / `E2E_APP_DATABASE_URL`):

```sh
(cd backend && cargo build --bins)
(cd frontend && pnpm exec playwright install chromium && pnpm test:e2e)
```

The session cookie is `Secure`. Chrome and Firefox accept it on `http://localhost`, but not over `http://<LAN-IP>` (for example a phone on the same Wi-Fi), so logging in there fails. Testing on a phone needs HTTPS (provided automatically by `frontend/Caddyfile.prod` in production).

### Scenario tests

Each file in `backend/tests/scenarios/` is one story: accounts, events and the figures they must give. `cargo test --test scenarios` replays every file twice, on the domain alone and through the HTTP API on Postgres. To add one, copy `TEMPLATE.yaml` there, which documents the format, give it a new number and fill it in.

## Create an invite

Sign-up is invite-only. With the database running (from `backend/`):

```sh
cargo run --bin create_invite -- [--max-uses N] [--days D]   # defaults: 1 use, 14 days
```

It prints the code and the sign-up link `{APP_FRONTEND_ORIGIN}/signup?invite=<code>`. Set `APP_SIGNUP_MODE=public` to allow sign-up without an invite code (optionally configure `RESEND_API_KEY` and `EMAIL_FROM` for email verification and password reset).

## OAuth for local testing

Google and Kakao login are optional; a provider stays disabled while its client id in `.env` is empty. Automated tests use a mock provider and need no keys. To try the real login on `http://localhost:5173`:

- **Google**: in Google Cloud Console, create an OAuth client of type "Web application" with the redirect URI `http://localhost:5173/api/v1/auth/oauth/google/callback`. Put its id and secret in `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET`.
- **Kakao**: in Kakao Developers, create an app, turn on Kakao Login, add the redirect URI `http://localhost:5173/api/v1/auth/oauth/kakao/callback`, and enable the consent items nickname and email. Put the REST API key in `KAKAO_CLIENT_ID`, and the client secret (if you turned it on) in `KAKAO_CLIENT_SECRET`.

Restart the API after editing `.env`. In production, the redirect URIs use `APP_FRONTEND_ORIGIN` (`https://<APP_DOMAIN>`) instead of `http://localhost:5173`.

## Production deployment

Production runs behind Caddy automatic HTTPS using `docker-compose.prod.yml` and `frontend/Caddyfile.prod` (no exposed database port, security headers, `no-store` for `index.html`/`sw.js`, immutable caching for `/assets/*`). All base images (`rust:1-trixie`, `debian:trixie-slim`, `node:26-alpine`, `caddy:2-alpine`, `postgres:18`) publish official `linux/arm64` manifests for Oracle Cloud Always Free (Ampere A1, Seoul region).

On the server (with DNS pointing `APP_DOMAIN` to the server and ports `80`/`443` open):

```sh
cp .env.prod.example .env.prod               # fill in APP_DOMAIN, strong random passwords, optional OAuth keys
docker compose -f docker-compose.prod.yml --env-file .env.prod up -d --build --wait
docker compose -f docker-compose.prod.yml --env-file .env.prod exec backend create_invite
```

## Encrypted backups and restore

`scripts/backup.sh` runs `pg_dump --format=custom --no-owner` (preserving RLS policies and role grants) and pipes directly into `age` (recommended) or `gpg`. It passes `--env-file .env.prod` (override via `ENV_FILE`) to Docker Compose, refuses to run unencrypted, keeps local copies for `KEEP_DAYS` (default 14), and uploads with `rclone` if `BACKUP_REMOTE` is set.

Example nightly cron job (03:15 UTC):

```cron
15 3 * * * cd /srv/cashflow && AGE_RECIPIENT=age1... BACKUP_DIR=/var/backups/cashflow BACKUP_REMOTE=oci:cashflow-backups ./scripts/backup.sh >> /var/log/cashflow-backup.log 2>&1
```

To restore (stop `backend` first so no pool connections hold locks; streams decrypted data directly into `pg_restore` without writing plaintext to disk; test periodically on a throwaway database):

```sh
docker compose -f docker-compose.prod.yml --env-file .env.prod stop backend
CONFIRM_RESTORE=yes AGE_IDENTITY=/path/to/age-key.txt ./scripts/restore.sh /var/backups/cashflow/cashflow-YYYYMMDDTHHMMSSZ.dump.age
docker compose -f docker-compose.prod.yml --env-file .env.prod start backend
```

For GPG-encrypted backups, set `GPG_RECIPIENT=...` when backing up and omit `AGE_IDENTITY` when restoring.

## CI

[`.github/workflows/ci.yml`](.github/workflows/ci.yml) runs on every push to `main` and on every pull request:

- **backend**: `cargo fmt --check`, migrations against Postgres 18, `cargo sqlx prepare --check` (committed `backend/.sqlx/` is current), `cargo clippy -D warnings`, `cargo test`.
- **frontend**: `pnpm install --frozen-lockfile`, `typecheck`, `lint`, `test`, `build`.
- **api-drift**: regenerates the API client with `./scripts/gen-api.sh` and fails if `frontend/src/lib/api/` differs from what is committed. Fix: run the script and commit the result.
- **e2e**: builds the API and runs the Playwright tests in Chromium against Postgres 18. Traces of failed tests are uploaded as an artifact.
