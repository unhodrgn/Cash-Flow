# Cash Flow — instructions for coding agents

Personal finance web app (PWA) for a group of friends: quick expense entry on phones, correct cash-flow / consumption / net-worth reports, 4 currencies (KRW, VND, CNY, USD), 4 UI languages (vi, ko, en, zh).

## Read first
- Design: `docs/2026-12-21-cashflow-design.md` — the source of truth. If a task conflicts with it, stop and say so instead of guessing.
- Financial rules come from the original spec in `docs/spec/` and the scenarios in `docs/scenarios/`. Do not invent accounting rules.
- Decisions: `docs/decisions/` (one file per decision).

## How to work
- **Think before coding.** State your assumptions. If a request has more than one reading, list them and ask; do not pick one silently. If a simpler approach exists, say so.
- **Simplicity first.** Write the minimum code that solves the task: no features, options, abstractions or "for later" code nobody asked for, and no error handling for cases that cannot happen.
- **Surgical changes.** Every changed line must trace to the task. Do not reformat, refactor or "improve" nearby code; match the existing style. Remove only what your own change made unused; mention other dead code instead of deleting it.
- **Goal-driven.** Turn the task into a check you can run (a failing test, a scenario, a command), then work until it passes. For multi-step tasks, state a short plan with one check per step.

## Hard rules
- **No git commit, no git push.** The owner reviews every change with `git diff` and commits himself. Do not create branches or tags either.
- Money is always an integer in the currency's minor unit (`i64` in Rust, `number` holding an integer in TS, `BIGINT` in SQL). Never use floating point for money.
- Every ledger entry must balance per currency (sum of postings = 0). Never bypass the domain constructors to write postings.
- `backend/src/domain/` stays pure: no database, HTTP, clock or randomness. Pass those in.
- Every user-owned table has `user_id` and Row Level Security. Database access goes through the helper that sets `app.user_id` for the transaction.
- Never log amounts, descriptions, tokens or passwords.
- No secrets in the repo. Configuration comes from environment variables; `.env` is git-ignored, `.env.example` documents the keys.
- Do not add dependencies beyond those listed in the design without saying why in your summary.

## Stack
- Backend: Rust (stable), Axum, Tokio, SQLx (Postgres, migrations in `backend/migrations/`), utoipa for OpenAPI.
- Frontend: React + TypeScript + Vite, Tailwind CSS, shadcn/ui, TanStack Query, React Router, i18next, vite-plugin-pwa. Package manager: pnpm.
- Database: PostgreSQL in Docker for local development (`docker compose up -d db`).
- Production target: Oracle Cloud Ampere A1 → images must build for `linux/arm64`.

## Before you finish a task
- Backend: `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test` all pass.
- Frontend: `pnpm typecheck`, `pnpm lint`, `pnpm test` all pass.
- Write or update tests for any behaviour you change; ledger rules need a scenario or unit test.
- End with a short summary: files changed, how you verified it, anything left undone or uncertain.
