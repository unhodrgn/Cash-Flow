# 0001 — Database roles, same-origin deployment and RLS scope

Status: accepted (owner confirmed, 2026-12-22)

## Context
Spec §8 requires the API to connect as a non-owner role without BYPASSRLS, because a superuser or owner bypasses Row Level Security. Session cookies and OAuth redirects also depend on whether the frontend and API share an origin.

## Decision
1. **Same-origin deployment.** Caddy serves the built frontend and proxies `/api`; in dev the Vite proxy does the same. Session cookies are first-party and OAuth redirect URIs are `{APP_FRONTEND_ORIGIN}/api/v1/auth/oauth/{provider}/callback`.
2. **What RLS covers.** User-owned data tables (the ledger from Step 3 on) have `user_id`, `ENABLE` + `FORCE ROW LEVEL SECURITY` and a `user_isolation` policy on `app.user_id`. The auth tables (`users`, `sessions`, `invites`, `oauth_identities`) are read before a user is known, so they have no RLS and are touched only by `auth/` and `db/` code.
3. **Two database URLs.** `DATABASE_URL` is the owner (`cashflow`): migrations, sqlx-cli, compile-time macros, test setup. `APP_DATABASE_URL` is the API pool and logs in as `cashflow_app`, a LOGIN role without SUPERUSER or BYPASSRLS. Migrations create the role without a password; `scripts/dev-db-app-role.sh` sets one locally, production sets its own. We rejected `SET LOCAL ROLE cashflow_app` on an owner pool: `RESET ROLE` undoes it and regains the owner.
4. `db::app_tx` (auth tables) and `db::user_tx` (also sets `app.user_id`, for user-owned tables) are the only way handlers touch the database. `counterparties` is the first user-owned table and the test bed.

## Consequences
- A query without `app.user_id`, or with another user's id, sees no rows and cannot insert for someone else, even with hand-crafted SQL.
- Every migration adding a table must grant privileges to `cashflow_app`.
- Deployment needs both URLs.
- Rejecting same-origin would require a configurable API base URL and cross-site cookie rules.
