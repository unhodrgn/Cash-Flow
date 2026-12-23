# Cash Flow

[![CI](https://github.com/unhodrgn/Cash-Flow/actions/workflows/ci.yml/badge.svg)](https://github.com/unhodrgn/Cash-Flow/actions/workflows/ci.yml)

A multi-currency personal finance app for friends who live across currencies (KRW, VND, CNY, USD). Record a spending event in a few seconds on your phone, then see where your money went (consumption by category), how cash actually moved and carries over month to month (cash flow), and what you own, are owed and owe (balance sheet / net worth). The core promise: one entry, recorded once, is used correctly by every report.

What works today: invite-only accounts; bank, cash, card, loan and deposit accounts in four currencies; people and categories; every kind of entry (expenses, income, transfers, shared bills, lending and borrowing, card payments, refunds, deposits, currency exchange) recorded, edited and deleted from a phone-sized screen; a list of entries that still need a category; three reports, each currency on its own and with a converted total in your base currency: the monthly cash-flow table (with the effect of exchange rates), spending by category and net worth on any date; cash-flow and spending amounts open the entries behind them; daily exchange rates (ExchangeRate-API) with your own overrides; and a suggested received amount when recording a currency exchange (filled only when you tap to use it). The installable app, export/import and deployment come next.

## Layout

```
backend/    Rust API (src/, migrations/, tests/)
frontend/   PWA (created in step 1 task 3)
scripts/    helper scripts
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

The session cookie is `Secure`. Chrome and Firefox accept it on `http://localhost`, but not over `http://<LAN-IP>` (for example a phone on the same Wi-Fi), so logging in there fails. Testing on a phone needs HTTPS, which comes with the Step 7 deploy.

### Scenario tests

Each file in `backend/tests/scenarios/` is one story: accounts, events and the figures they must give. `cargo test --test scenarios` replays every file twice, on the domain alone and through the HTTP API on Postgres. To add one, copy `TEMPLATE.yaml` there, which documents the format, give it a new number and fill it in.

## Create an invite

Sign-up is invite-only. With the database running (from `backend/`):

```sh
cargo run --bin create_invite -- [--max-uses N] [--days D]   # defaults: 1 use, 14 days
```

It prints the code and the sign-up link `{APP_FRONTEND_ORIGIN}/signup?invite=<code>`.

## OAuth for local testing

Google and Kakao login are optional; a provider stays disabled while its client id in `.env` is empty. Automated tests use a mock provider and need no keys. To try the real login on `http://localhost:5173`:

- **Google**: in Google Cloud Console, create an OAuth client of type "Web application" with the redirect URI `http://localhost:5173/api/v1/auth/oauth/google/callback`. Put its id and secret in `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET`.
- **Kakao**: in Kakao Developers, create an app, turn on Kakao Login, add the redirect URI `http://localhost:5173/api/v1/auth/oauth/kakao/callback`, and enable the consent items nickname and email. Put the REST API key in `KAKAO_CLIENT_ID`, and the client secret (if you turned it on) in `KAKAO_CLIENT_SECRET`.

Restart the API after editing `.env`. In production, the redirect URIs use `APP_FRONTEND_ORIGIN` instead of `http://localhost:5173`.

## CI

[`.github/workflows/ci.yml`](.github/workflows/ci.yml) runs on every push to `main` and on every pull request:

- **backend**: `cargo fmt --check`, migrations against Postgres 18, `cargo sqlx prepare --check` (committed `backend/.sqlx/` is current), `cargo clippy -D warnings`, `cargo test`.
- **frontend**: `pnpm install --frozen-lockfile`, `typecheck`, `lint`, `test`, `build`.
- **api-drift**: regenerates the API client with `./scripts/gen-api.sh` and fails if `frontend/src/lib/api/` differs from what is committed. Fix: run the script and commit the result.
