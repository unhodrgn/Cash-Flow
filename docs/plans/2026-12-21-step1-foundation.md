# Step 1 — Foundation Implementation Plan

> **For agentic workers:** Implement exactly one task per session, in order. Steps use checkbox (`- [ ]`) syntax. **No git commit, no git push** — the owner reviews `git diff` and commits after each task.

**Goal:** A runnable skeleton: Rust API with a health check against Postgres, OpenAPI-generated TypeScript client, a React PWA shell with light/dark theme and 4 languages, and CI that guards all of it.

**Architecture:** Monorepo. `backend/` is one Rust crate (`cashflow-api`) exposing `app(state) -> Router` from `lib.rs` so tests can call it without a network. `frontend/` is a Vite SPA that talks to `/api/v1` through a client generated from the backend's OpenAPI document. Postgres runs in Docker locally and as a service container in CI.

**Tech Stack:** Rust stable, Axum, Tokio, SQLx 0.9 (Postgres, migrations, offline query data), utoipa, tower-http · PostgreSQL 18 · React, TypeScript, Vite, Tailwind CSS, shadcn/ui, React Router, TanStack Query, i18next, openapi-typescript, openapi-fetch, Vitest · pnpm · GitHub Actions.

**Spec:** `docs/2026-12-21-cashflow-design.md` (§6 architecture, §11 i18n, §13 API conventions, §14 testing, §16 step 1).

## Global Constraints

- No git commit, no git push, no new branches or tags.
- Ports: Postgres `5432`, API `8080`, Vite dev server `5173`.
- Local database: user `cashflow`, password `cashflow`, database `cashflow` (local only; never used in production).
- Environment variables: `DATABASE_URL`, `APP_BIND_ADDR` (default `127.0.0.1:8080`), `APP_FRONTEND_ORIGIN` (default `http://localhost:5173`), `RUST_LOG`. `.env` is git-ignored; `.env.example` lists every key.
- All API routes live under `/api/v1`. Errors are JSON: `{ "error": { "code": "<snake_case>", "message": "<text>" } }`.
- SQLx query macros are used for SQL; offline query data is committed in `backend/.sqlx/` so builds work without a database.
- Frontend package manager: pnpm. Locales: `vi`, `ko`, `en`, `zh`; fallback `en`.
- Browser storage keys: `cashflow.theme`, `cashflow.lang`. Every storage read/write is wrapped in try/catch.
- Owner's shell is fish; any helper script is a bash script with `#!/usr/bin/env bash` so it runs from any shell.

## Review Focus

1. **Database down when the API starts** → the API still starts and `GET /api/v1/health` answers `503` with `"database":"unavailable"` instead of crashing (Task 1 test `health_reports_unavailable_database`).
2. **A translation key missing in one language** → test fails naming the locale and key (Task 3 test `locale files have identical keys`).
3. **Browser storage blocked (private mode, storage throws)** → theme and language still switch for the session (Task 3 test `works when localStorage throws`).
4. **Unknown API path** → JSON `404` with code `not_found`, never an HTML page (Task 2 test `unknown_route_returns_json_404`).
5. **Request from a foreign origin** → no CORS allow header; only `APP_FRONTEND_ORIGIN` is allowed (Task 2 test `cors_allows_only_frontend_origin`).

---

### Task 1: Local database, backend skeleton and health check

**Files:**
- Already present (project skeleton): `.gitignore`, `.editorconfig`, `.env.example`, `docker-compose.yml`, `README.md`, empty folders under `backend/` with `.gitkeep` files (delete a `.gitkeep` once its folder has a real file)
- Modify: `README.md` (add backend run/test commands)
- Create: `backend/Cargo.toml`, `backend/src/lib.rs`, `backend/src/main.rs`, `backend/src/config.rs`, `backend/src/state.rs`, `backend/src/routes/mod.rs`, `backend/src/routes/health.rs`
- Create: `backend/migrations/0001_init.sql`
- Create: `backend/.sqlx/` (via `cargo sqlx prepare`)
- Test: `backend/tests/health.rs`, `backend/tests/migrations.rs`

**Interfaces:**
- Produces: `pub struct Config { pub database_url: String, pub bind_addr: SocketAddr, pub frontend_origin: String }` with `Config::from_env() -> Result<Config, ConfigError>` (missing `DATABASE_URL` → error message naming the variable).
- Produces: `#[derive(Clone)] pub struct AppState { pub pool: PgPool, pub config: Arc<Config> }`.
- Produces: `pub fn app(state: AppState) -> axum::Router` in `lib.rs`.
- Produces: `GET /api/v1/health` → `200 {"status":"ok","database":"ok"}` or `503 {"status":"degraded","database":"unavailable"}`.

- [x] **Step 1: Repo files and database container** — done in the project skeleton (`docker-compose.yml` runs `postgres:18` on `127.0.0.1:5432`, health-checked). Only verify:
  Run: `cp -n .env.example .env; docker compose up -d db && docker compose ps` → Expected: `db` is `healthy`.

- [ ] **Step 2: Write the failing tests**
  - `backend/tests/migrations.rs`: `#[sqlx::test] async fn currencies_are_seeded(pool: PgPool)` asserts `SELECT code, minor_unit FROM currencies ORDER BY code` returns exactly `[("CNY",2),("KRW",0),("USD",2),("VND",0)]`.
  - `backend/tests/health.rs`:
    - `#[sqlx::test] async fn health_ok_with_database(pool)` — `GET /api/v1/health` via `tower::ServiceExt::oneshot` returns `200` and body `{"status":"ok","database":"ok"}`.
    - `#[tokio::test] async fn health_reports_unavailable_database()` — state built with `PgPoolOptions::new().acquire_timeout(1s).connect_lazy("postgres://cashflow:wrong@127.0.0.1:1/none")`; returns `503` and `{"status":"degraded","database":"unavailable"}`.
  Run: `cd backend && cargo test` → Expected: compile failure / FAIL (nothing implemented).

- [ ] **Step 3: Implement**
  - `0001_init.sql`: `CREATE EXTENSION IF NOT EXISTS citext;` and table `currencies(code char(3) PRIMARY KEY, minor_unit smallint NOT NULL CHECK (minor_unit BETWEEN 0 AND 4))` seeded with KRW 0, VND 0, CNY 2, USD 2.
  - `main.rs`: load `.env` if present (dotenvy), init `tracing_subscriber` from `RUST_LOG`, `Config::from_env()`, pool via `connect_lazy` (so the server starts even if the DB is down), run `sqlx::migrate!()` and log (not panic) if it fails, serve `app(state)` on `bind_addr`, graceful shutdown on Ctrl-C.
  - Health handler runs `SELECT 1` with the pool and maps success/failure to the two responses above.

- [ ] **Step 4: Verify**
  Run: `cargo sqlx migrate run && cargo sqlx prepare && cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all --check`
  Expected: all pass; `backend/.sqlx/` contains query files.
  Run: `cargo run` then `curl -s localhost:8080/api/v1/health` → `{"status":"ok","database":"ok"}`.

- [ ] **Step 5: Stop for review** — owner reviews `git diff` and commits.

---

### Task 2: API conventions — errors, CORS, OpenAPI

**Files:**
- Create: `backend/src/error.rs`, `backend/src/openapi.rs`, `backend/src/bin/export_openapi.rs`
- Modify: `backend/src/lib.rs`, `backend/src/routes/mod.rs`, `backend/src/routes/health.rs`
- Test: `backend/tests/api_conventions.rs`

**Interfaces:**
- Consumes: `app(state)`, `AppState`, `Config` (Task 1).
- Produces: `pub struct ApiError { pub status: StatusCode, pub code: &'static str, pub message: String }` implementing `IntoResponse` with the Global Constraints JSON shape; constructors `ApiError::not_found()`, `ApiError::internal()` (message `"Internal server error"`, details only logged).
- Produces: `pub fn openapi() -> utoipa::openapi::OpenApi` (title `Cash Flow API`, version `0.1.0`), served at `GET /api/v1/openapi.json`.
- Produces: binary `export_openapi` printing `openapi()` as pretty JSON to stdout (no database needed).

- [ ] **Step 1: Write the failing tests** (`api_conventions.rs`, using `oneshot` and a lazy pool)
  - `unknown_route_returns_json_404` — `GET /api/v1/does-not-exist` → `404`, `content-type: application/json`, body `error.code == "not_found"`.
  - `openapi_lists_health` — `GET /api/v1/openapi.json` → `200`, JSON has key `paths["/api/v1/health"]["get"]`.
  - `cors_allows_only_frontend_origin` — `OPTIONS /api/v1/health` with `Origin: http://localhost:5173` and `Access-Control-Request-Method: GET` → response has `access-control-allow-origin: http://localhost:5173` and `access-control-allow-credentials: true`; same request with `Origin: https://evil.example` → no `access-control-allow-origin` header.
  Run: `cargo test --test api_conventions` → Expected: FAIL.

- [ ] **Step 2: Implement** — fallback handler returns `ApiError::not_found()`; `tower_http::cors::CorsLayer` with exactly `config.frontend_origin`, credentials allowed, methods GET/POST/PUT/PATCH/DELETE, headers `content-type`, `x-requested-with`, `idempotency-key`; annotate the health handler and its response schema with utoipa.

- [ ] **Step 3: Verify**
  Run: `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all --check && cargo run --bin export_openapi | head -5`
  Expected: all tests pass; the last command prints the start of a JSON document containing `"openapi"`.

- [ ] **Step 4: Stop for review** — owner reviews `git diff` and commits.

---

### Task 3: Frontend shell — theme and four languages

**Files:**
- Create: `frontend/` via Vite React-TS template, then Tailwind CSS and shadcn/ui (`components.json`, `src/components/ui/button.tsx`, `src/components/ui/dropdown-menu.tsx`)
- Create: `frontend/src/lib/storage.ts`, `frontend/src/theme/ThemeProvider.tsx`, `frontend/src/theme/ThemeToggle.tsx`, `frontend/src/i18n/index.ts`, `frontend/src/i18n/locales/{vi,ko,en,zh}.json`, `frontend/src/i18n/LanguageSwitcher.tsx`, `frontend/src/app/App.tsx`, `frontend/src/app/routes.tsx`, `frontend/src/pages/HomePage.tsx`, `frontend/src/pages/NotFoundPage.tsx`
- Test: `frontend/src/theme/ThemeProvider.test.tsx`, `frontend/src/i18n/i18n.test.ts`

**Interfaces:**
- Produces: `safeGet(key: string): string | null` and `safeSet(key: string, value: string): void` in `lib/storage.ts` (never throw).
- Produces: `type Theme = "light" | "dark" | "system"`; `useTheme(): { theme: Theme; setTheme(t: Theme): void }`. Effective dark mode toggles class `dark` on `document.documentElement`; `system` follows `prefers-color-scheme`.
- Produces: `type Locale = "vi" | "ko" | "en" | "zh"`; i18next initialised in `i18n/index.ts`; initial language = stored `cashflow.lang` → first supported `navigator.languages` entry → `en`.
- Produces: package scripts `dev`, `build`, `preview`, `typecheck` (`tsc -b --noEmit` or equivalent), `lint`, `test` (`vitest run`).

Locale copy (exact):

| key | vi | ko | en | zh |
|---|---|---|---|---|
| `app.title` | Cash Flow | Cash Flow | Cash Flow | Cash Flow |
| `home.tagline` | Ghi chép trong vài giây. Biết tiền của bạn đi đâu. | 몇 초 만에 기록하고, 돈의 흐름을 한눈에. | Record in seconds. See where your money goes. | 几秒记一笔，看清钱去了哪里。 |
| `health.ok` | Đã kết nối máy chủ | 서버 연결됨 | Server connected | 服务器已连接 |
| `health.unavailable` | Không kết nối được máy chủ | 서버에 연결할 수 없음 | Server unavailable | 无法连接服务器 |
| `theme.light` | Sáng | 라이트 | Light | 浅色 |
| `theme.dark` | Tối | 다크 | Dark | 深色 |
| `theme.system` | Theo hệ thống | 시스템 | System | 跟随系统 |
| `settings.language` | Ngôn ngữ | 언어 | Language | 语言 |
| `notFound.title` | Không tìm thấy trang | 페이지를 찾을 수 없음 | Page not found | 页面未找到 |

Language names in the switcher are shown in their own language: Tiếng Việt, 한국어, English, 中文.

- [ ] **Step 1: Write the failing tests**
  - `i18n.test.ts` › `locale files have identical keys` — flattens all four JSON files; for every key in any file, expects it in every file; failure message names locale and key.
  - `i18n.test.ts` › `switching to ko shows Korean tagline` — render `HomePage`, `changeLanguage("ko")`, expect text `몇 초 만에 기록하고, 돈의 흐름을 한눈에.`.
  - `ThemeProvider.test.tsx` › `dark adds class and persists` — `setTheme("dark")` → `document.documentElement.classList.contains("dark")` and `localStorage["cashflow.theme"] === "dark"`.
  - `ThemeProvider.test.tsx` › `system follows prefers-color-scheme` — mock `matchMedia` dark → class present; light → absent.
  - `ThemeProvider.test.tsx` › `works when localStorage throws` — stub `localStorage.getItem/setItem` to throw; `setTheme("dark")` still applies the class and nothing throws.
  Run: `pnpm test` → Expected: FAIL.

- [ ] **Step 2: Implement** the files above. Header shows `app.title`, `ThemeToggle` (dropdown: light / dark / system) and `LanguageSwitcher`; `HomePage` shows `home.tagline`; unknown routes render `NotFoundPage`. Set `<html lang>` to the active locale. Layout must be usable at 360 px width.

- [ ] **Step 3: Verify**
  Run: `pnpm typecheck && pnpm lint && pnpm test && pnpm build` → Expected: all pass.
  Run: `pnpm dev`, open `http://localhost:5173` → switching theme and each of the 4 languages works; reload keeps the choice.

- [ ] **Step 4: Stop for review** — owner reviews `git diff` and commits.

---

### Task 4: Generated API client and live health badge

**Files:**
- Create: `scripts/gen-api.sh`, `frontend/src/lib/api/openapi.json` (generated), `frontend/src/lib/api/schema.d.ts` (generated), `frontend/src/lib/api/client.ts`, `frontend/src/features/health/HealthBadge.tsx`
- Modify: `frontend/vite.config.ts` (dev proxy), `frontend/src/app/App.tsx` (QueryClientProvider), `frontend/src/pages/HomePage.tsx`, `frontend/package.json` (script `api:generate`)
- Test: `frontend/src/features/health/HealthBadge.test.tsx`

**Interfaces:**
- Consumes: `export_openapi` binary (Task 2); i18n keys `health.ok`, `health.unavailable` (Task 3).
- Produces: `scripts/gen-api.sh` — runs `cargo run --quiet --manifest-path backend/Cargo.toml --bin export_openapi > frontend/src/lib/api/openapi.json`, then `pnpm --dir frontend exec openapi-typescript src/lib/api/openapi.json -o src/lib/api/schema.d.ts`. Exposed as `pnpm api:generate`.
- Produces: `export const api = createClient<paths>({ baseUrl: "", credentials: "include" })` in `client.ts`; every request sends header `X-Requested-With: cashflow`.
- Produces: `<HealthBadge />` using TanStack Query on `GET /api/v1/health`.

- [ ] **Step 1: Write the failing tests** (`HealthBadge.test.tsx`, mock `fetch`)
  - `shows connected when API is healthy` — 200 `{"status":"ok","database":"ok"}` → text from `health.ok`.
  - `shows unavailable on 503` — 503 body → text from `health.unavailable`.
  - `shows unavailable on network error` — fetch rejects → text from `health.unavailable`.
  Run: `pnpm test` → Expected: FAIL.

- [ ] **Step 2: Implement** — Vite dev proxy `/api` → `http://127.0.0.1:8080`; generate the client; render the badge on `HomePage`; health query does not retry more than once.

- [ ] **Step 3: Verify**
  Run: `./scripts/gen-api.sh && pnpm --dir frontend typecheck && pnpm --dir frontend test`
  Expected: pass; `git status` shows no changes to generated files after a second `./scripts/gen-api.sh` run.
  Manual: with `cargo run` and `pnpm dev` running, the badge shows "Server connected"; stop the DB container → after reload it shows "Server unavailable".

- [ ] **Step 4: Stop for review** — owner reviews `git diff` and commits.

---

### Task 5: Continuous integration

**Files:**
- Create: `.github/workflows/ci.yml`
- Modify: `README.md` (CI badge and what CI checks)

**Interfaces:**
- Consumes: commands from Tasks 1–4.

- [ ] **Step 1: Write the workflow** — triggers: `push` and `pull_request`. Jobs:
  - `backend` — `ubuntu-latest`, service `postgres:18` (env as Global Constraints, health-checked), Rust stable with `rustfmt`, `clippy`, cache via `Swatinem/rust-cache`. Steps: `cargo fmt --all --check`; install `sqlx-cli` (`--no-default-features --features rustls,postgres`, cached); `cargo sqlx migrate run`; `cargo sqlx prepare --check`; `cargo clippy --all-targets -- -D warnings`; `cargo test`. `working-directory: backend`, `DATABASE_URL` pointing at the service.
  - `frontend` — Node LTS, pnpm via `pnpm/action-setup`, cached store. Steps: `pnpm install --frozen-lockfile`, `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build`. `working-directory: frontend`.
  - `api-drift` — needs Rust + pnpm; runs `./scripts/gen-api.sh` then `git diff --exit-code frontend/src/lib/api/` (fails if the committed client is stale).

- [ ] **Step 2: Verify locally** — run every command the workflow runs, in the same order, from a clean checkout of the working tree. Expected: all pass. (The real check happens when the owner pushes.)

- [ ] **Step 3: Stop for review** — owner reviews `git diff`, commits, pushes, and confirms all three jobs are green on GitHub.

---

## Done when

- `docker compose up -d db`, `cargo run` (in `backend/`) and `pnpm dev` (in `frontend/`) give a page at `http://localhost:5173` with theme switch, 4 languages and a green "Server connected" badge.
- All three CI jobs are green on GitHub.
