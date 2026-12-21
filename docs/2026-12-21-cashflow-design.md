# Cash Flow — Design Document

Status: draft for review · Date: 2026-12-21 · Owner: Long (code) · Financial rules: project partner (author of the original Chinese spec)

Source spec: `CashFlow_项目说明与协作指南` (Chinese original) and its Vietnamese translation. Section numbers like "spec §6" refer to that document. This design implements the spec; where the spec leaves a choice open, this document marks the default and lists it under Open Items.

---

## 1. Intent

Friends who live across currencies (KRW, VND, CNY, USD) want to record a spending event in a few seconds on their phone and later see, correctly:

- where their money went (consumption by category),
- how cash actually moved and what carries over month to month (cash flow),
- what they own, what others owe them, and what they owe (balance sheet / net worth).

The core promise (spec §1.3): **one entry, recorded once, is used correctly by every report.** A credit-card lunch is consumption on the purchase day and a cash outflow only on the payment day; paying for a friend is a receivable, not consumption; getting it back is not income.

## 2. Users and access

- Users: the owner's friends. Each user has a fully separate ledger.
- Phase 1: invite-only (invite codes / invite links). Later: public sign-up.
- Admin (Long) can technically read the database; no end-to-end encryption. Policy: admin does not read user ledgers; this is stated in the privacy notice. Database-level isolation (RLS) still applies between users.

## 3. Goals, non-goals, anti-goals

**Goals (first release, "core")**
- Invite-only sign-up; login by email+password, Google, Kakao.
- Accounts with opening balances; per-user base currency, language, timezone.
- All event types in spec §6: expense, income, own-account transfer, credit-card purchase and payment, lend / borrow / repay, pay-for-friend (non-linked split), refund, deposit paid / returned, currency exchange, balance adjustment.
- Quick entry form optimised for phones; edit and void; "to be confirmed" bucket.
- Reports: monthly cash-flow table (spec §8.2), consumption by category with drill-down, balance sheet / net worth, period carry-over.
- 4 currencies, 4 UI languages (vi, ko, en, zh), dark and light themes, installable PWA.
- Data export (and re-import without duplicates), account deletion, privacy notice.

**Later phases (designed for now, built later)**
- Budgets and recurring bills; notifications (bill due, daily reminder, budget warning).
- Natural-language entry via an LLM ("ăn trưa 9500").
- Receipt photo entry (OCR / vision model).
- Linked splits between users (Splitwise-style).
- Cash forecast calendar (spec §4 step 7, §8.6).
- Public sign-up.

**Non-goals**
- Automatic bank / card sync (Korean MyData requires an FSC licence).
- Bank statement import (explicitly dropped by owner).
- Native iOS/Android apps in the first release (no Mac; PWA instead).
- Tax reporting; investment valuation; asset depreciation (spec §6 note).
- Offline entry in the first release.

**Anti-goals (failure even if it "works")**
- Any report that double counts: credit-card principal counted as consumption twice, internal transfers counted as spending, repaid loans counted as income (spec §11.2).
- Planned / expected amounts leaking into actual balances.
- Mixing currencies by simple addition.
- One user able to see another user's data.
- Silent guessing: an uncertain category or type must be visible as "to be confirmed", never hidden.

## 4. Constraints

- Running cost under ~10,000 KRW/month total (hosting + DB + AI APIs).
- Backend in Rust; database PostgreSQL (owner's choice).
- No Mac available → web/PWA only for now.
- Team: Long writes code (with AI coding assistance); partner owns financial rules and test scenarios.

## 5. Approaches considered

### 5.1 Ledger model
| Option | Trade-off | Decision |
|---|---|---|
| A. Single `transactions` table with a `type` column, reports via `CASE` logic per type | Fast to start; every new event type adds special cases to every report; card/refund/split logic leaks everywhere | Rejected |
| B. Double-entry: events produce balanced postings to accounts; reports are sums over account sets | More concepts up front; every report becomes a simple sum; balance errors are structurally impossible | **Chosen** |

### 5.2 Client platform
| Option | Trade-off | Decision |
|---|---|---|
| PWA (mobile-first web) | One codebase, no Mac, no store fees; push works on iOS 16.4+ only when installed to home screen | **Chosen (owner)** |
| React Native / Expo | Real store apps; iOS cloud builds possible; Apple developer fee alone exceeds budget; separate desktop UI needed | Later, if needed |
| Both now | ~2× work | Rejected |

### 5.3 Authentication
| Option | Trade-off | Decision |
|---|---|---|
| Hosted provider (Supabase Auth, Clerk…) | Less security code; vendor coupling; Kakao support and free-tier limits vary | Rejected for now |
| In-house with vetted crates (argon2, oauth2, server sessions) | No vendor, no cost, owner learns; owner carries security responsibility → strict checklist (§10) | **Chosen (Claude's call)** |

### 5.4 Frontend framework
| Option | Trade-off | Decision |
|---|---|---|
| Next.js | SSR/SEO not needed behind login; adds a Node server to host | Rejected |
| React + Vite SPA, static hosting | Simple, cheap, pairs with a Rust API | **Chosen (Claude's call)** |

## 6. Architecture

```
[PWA: React + Vite + TS]  --HTTPS JSON /api/v1-->  [Rust: Axum]  --SQLx-->  [PostgreSQL + RLS]
   static hosting                                   │  background jobs (FX fetch; later reminders)
   (e.g. Cloudflare Pages)                          └─ OpenAPI spec (utoipa) → generated TS client
```

**Backend crates (planned):** axum, tokio, sqlx (postgres, migrations, compile-time checked queries), serde, utoipa, argon2, oauth2, rand, time, rust_decimal (FX maths only), tracing, reqwest, tower / tower-http (CORS, limits, tracing), thiserror.

**Frontend:** React, TypeScript, Vite, Tailwind CSS, shadcn/ui (light/dark), TanStack Query, React Router, react-hook-form + zod, i18next, Recharts (via shadcn charts), vite-plugin-pwa, openapi-typescript + openapi-fetch.

**Backend module layout:**
```
backend/src/
  domain/    pure Rust: event types → postings; validation; no I/O
  db/        SQLx queries; transaction helper that sets RLS context
  auth/      passwords, sessions, OAuth (Google, Kakao), invites
  reports/   cash flow, consumption, balance sheet queries
  fx/        rates fetch + conversion
  jobs/      scheduled tasks
  routes/    HTTP handlers + OpenAPI annotations
  config.rs, error.rs, main.rs
```
The `domain` module is the heart of the system and is where the partner's rules live. It must stay free of database and HTTP code so it can be tested exhaustively.

## 7. Domain model (double-entry)

### 7.1 Concepts
- **Account** — a bucket with a `kind`:
  - `asset` (bank, cash, wallet, deposit, other asset); flag `is_cash` marks accounts inside the "managed cash" scope (spec §2.1). Deposits and other assets have `is_cash = false`.
  - `liability` (credit card, loan).
  - `receivable` / `payable` — one per counterparty, created on demand.
  - `income` (salary/part-time, translation, interpreting, scholarship, other).
  - `expense` — categories; hierarchical via `parent_id`. Default top-level set (from the original spreadsheet, decided 2026-12-21): Rent, Telecom, Transport, Education, Living costs, Health insurance, Medical. Living costs children: Food, Coffee & drinks, Household, Entertainment, Clothing. System categories: Fees & Interest, Uncategorised. Users can add, rename, archive.
  - `equity` — system accounts: Opening Balance, Balance Adjustment, FX Trading.
  - Each account has exactly one `currency`. Expense/income categories are per-currency instances created on demand (an expense in VND posts to "Food (VND)"); reports group categories by a shared `category_key` across currencies.
- **Entry** — one real-world event. Fields: `occurred_on` (date in user's timezone), `event_type`, `description`, `raw_input`, `status` (`confirmed` | `to_confirm` | `void`; `planned` reserved for forecasts), `links` to related entries (refund → purchase, repayment → loan).
- **Posting** — one line of an entry: `account_id`, `amount_minor` (signed BIGINT, debit positive / credit negative), `currency`, optional `counterparty_id`.
- **Counterparty** — a person in the user's own ledger (non-linked in phase 1). Later may be linked to another user account.

### 7.2 Invariants (enforced in DB and domain)
1. For every entry and every currency: `SUM(amount_minor) = 0`. Enforced by a deferred constraint trigger at commit.
2. A posting's currency equals its account's currency.
3. Amounts are integers in the currency's minor unit (KRW 0, VND 0, CNY 2, USD 2 decimals). No floating point anywhere in money paths.
4. Void entries keep their postings for audit but are excluded from every report. Corrections replace the postings of the same entry and write an audit record; entries are never hard-deleted except on account deletion.
5. Entries in `to_confirm` status still count toward account balances (spec §5.3) and appear in a dedicated "To confirm" count/amount; their category may be the system category "Uncategorised".

### 7.3 Event → postings mapping (sign: + debit, − credit)

| Event (spec §6) | Postings |
|---|---|
| Expense paid from cash/bank 9,500 | Expense:Food +9,500 · Asset:Bank −9,500 |
| Expense by credit card 9,500 | Expense:Food +9,500 · Liability:Card −9,500 |
| Credit-card payment 9,500 | Liability:Card +9,500 · Asset:Bank −9,500 |
| Card interest / fees | Expense:Fees & Interest +x · Liability:Card −x |
| Own transfer A→B 100,000 (fee f) | Asset:B +100,000 · Asset:A −100,000; fee: Expense:Fees +f · Asset:A −f |
| Lend to friend 100,000 | Receivable:Friend +100,000 · Asset:Bank −100,000 |
| Friend repays loan | Asset:Bank +x · Receivable:Friend −x |
| Borrow from friend 200,000 | Asset:Bank +200,000 · Liability:Loan(Friend) −200,000 |
| Repay borrowed principal (+interest i) | Liability:Loan +p · Expense:Interest +i · Asset:Bank −(p+i) |
| Pay for a shared meal 60,000, my share 30,000 | Expense:Food +30,000 · Receivable:Friend +30,000 · Asset:Bank −60,000 |
| Pay entirely for a friend 30,000 | Receivable:Friend +30,000 · Asset:Bank −30,000 |
| Friend settles (partial allowed) | Asset:Bank +x · Receivable:Friend −x |
| Income 1,500,000 | Asset:Bank +1,500,000 · Income:Salary −1,500,000 |
| Refund to bank (links purchase) | Asset:Bank +r · Expense:<original category> −r |
| Refund to credit card | Liability:Card +r · Expense:<original category> −r |
| Pay refundable housing deposit | Asset:Deposit +d · Asset:Bank −d (deposit is non-cash) |
| Deposit returned | Asset:Bank +d · Asset:Deposit −d |
| Currency exchange 1,000 CNY → 190,000 KRW | Asset:KRW +190,000 KRW · Equity:FX −190,000 KRW · Equity:FX +1,000.00 CNY · Asset:CNY −1,000.00 CNY (fee as separate expense posting) |
| Opening balance | Asset/Liability ± · Equity:Opening ∓ |
| Balance adjustment (reason required) | Asset ± · Equity:Adjustment ∓ |

Notes:
- Consumption date vs cash date (spec §2.3, §6.1) falls out naturally: purchase and card payment are separate entries with their own dates.
- Refund attribution (decided 2026-12-21): **counted in the month the refund arrives**, linked to and labelled with the original purchase month (spec §6.3). Closed months never change after the fact.
- The domain layer exposes one constructor per event type, e.g. `card_purchase(...) -> Entry`, each validated and unit-tested against the partner's scenarios.

## 8. Database schema (first release)

```
users(id uuid pk, email citext unique null, email_verified bool, password_hash text null,
      display_name, locale, base_currency char(3), timezone, created_at, deleted_at)
oauth_identities(id, user_id fk, provider ('google'|'kakao'), provider_user_id, email null,
      unique(provider, provider_user_id))
sessions(id, user_id fk, token_hash bytea unique, created_at, expires_at, last_seen_at, user_agent)
invites(id, code_hash, created_by, max_uses, used_count, expires_at)
counterparties(id, user_id, name, note, archived)
accounts(id, user_id, name, kind, category_key null, parent_id null, currency char(3),
      is_cash bool, counterparty_id null, is_system bool, archived bool, sort_order)
entries(id, user_id, occurred_on date, event_type, description, raw_input, status,
      idempotency_key unique(user_id, idempotency_key), created_at, updated_at)
postings(id, entry_id fk, user_id, account_id fk, amount_minor bigint, currency char(3),
      counterparty_id null)
entry_links(from_entry_id, to_entry_id, kind ('refund_of'|'settles'|'repays'))
currencies(code pk, minor_unit smallint)           -- KRW 0, VND 0, CNY 2, USD 2
fx_rates(rate_date, base char(3), quote char(3), rate numeric(20,10), source, pk(rate_date, base, quote))
fx_overrides(user_id, rate_date, base, quote, rate)
audit_log(id, user_id, entry_id, action, before jsonb, after jsonb, at)
-- later: budgets, recurring_bills, push_subscriptions, notifications, ai_usage, splits
```

**Row Level Security**
- Every user-owned table has `user_id` and RLS enabled with policy `user_id = current_setting('app.user_id')::uuid`.
- The API connects as a non-owner role without `BYPASSRLS`. Each request runs in a transaction that first executes `SET LOCAL app.user_id = '<uuid>'` (helper in `db/`).
- Migrations run as a separate owner role.
- A test asserts user A cannot read or write user B's rows even with a hand-crafted query.

## 9. Reports (definitions)

All reports exclude `void` entries and (later) `planned` entries. Periods use the user's timezone.

| Report | Definition |
|---|---|
| Account balance at date D | Sum of postings on the account with `occurred_on ≤ D` |
| Cash balance | Sum over accounts with `is_cash = true` |
| Net cash flow (period) | Change in cash balance over the period; transfers between cash accounts net to zero automatically |
| Cash-flow table rows (spec §8.2) | Cash-account postings grouped by the *other side* of their entry: income sources; other inflows (borrowing, loan repayments received, deposit returned); expenses by category; other outflows (card payments, lending, loan repayment, deposit paid). When the other side has several postings (e.g. shared meal: my expense 30,000 + receivable 30,000 against bank −60,000), the cash amount is split across them in proportion, so the row totals always equal net cash flow |
| Consumption (period) | Sum of postings on expense accounts (refunds are negative), grouped by `category_key` and parent |
| Balance sheet at D | Assets (cash, receivables by counterparty, deposits, other) − liabilities (cards, loans) = net worth |
| Carry-over | Closing cash of period N = opening of N+1 (same currency, same account scope) |

Multi-currency display: each figure is computed per currency first; a converted total in the user's base currency is shown separately, labelled with rate, direction, source and date (spec §6.4). Original-currency figures are never overwritten.

The spec §9 worked example is the acceptance test for these definitions (expected: net cash flow 1,080,000; closing cash 2,080,000; consumption 450,000; receivable 10,000; card debt 40,000; net worth 2,050,000).

## 10. Authentication and security

- Passwords: argon2id with library defaults or stronger; minimum length 10; no composition rules.
- Sessions: 256-bit random token in an `HttpOnly; Secure; SameSite=Lax` cookie; only its SHA-256 hash is stored; sliding expiry; logout deletes the row; "log out all devices".
- CSRF: SameSite=Lax plus a required custom header (`X-Requested-With`) on state-changing requests; strict CORS to the frontend origin.
- OAuth (Google, Kakao): authorization-code flow with PKCE and `state`; identities keyed by `(provider, provider_user_id)`, not by email (Kakao may not return an email). Linking a provider to an existing account requires being logged in to that account.
- Invites: single- or multi-use codes, stored hashed, with expiry.
- Rate limiting on login, sign-up and password reset (per IP and per account).
- Email verification and password reset need an email sender (Open Items).
- Logs never contain amounts, descriptions or tokens; request IDs only.
- Secrets via environment variables; never committed.
- Checklist reference: OWASP ASVS level 1 for the first release.

## 11. Internationalisation and formatting

- UI strings in `frontend/src/i18n/locales/{vi,ko,en,zh}.json`; default from browser, overridable per user.
- Numbers, currency and dates formatted with the browser `Intl` APIs using the user's locale; currency minor units from the `currencies` table.
- System accounts and default categories store a `category_key`; their display names come from i18n files, so a user switching language sees translated category names. User-created names are shown as typed.

## 12. Exchange rates

- Daily job fetches rates for KRW, VND, CNY, USD and stores them in `fx_rates` with the source name.
- **The source must include VND**; ECB-based feeds (e.g. Frankfurter) do not. Decided: ExchangeRate-API Open Access endpoint (`https://open.er-api.com/v6/latest/{base}`) — free, no key, updated once a day, **requires visible attribution** to exchangerate-api.com in the UI, no historical endpoint. Consequence: rates exist only from the day the job starts; an entry dated earlier uses the earliest stored rate, and the UI says so. Fetch at most once a day and cache.
- Users may override a rate for a date; overrides win for that user only.
- Rates are used only for converted displays and for suggesting the received amount in an exchange entry; booked postings always use the actual amounts.

## 13. API conventions

- REST + JSON under `/api/v1`; OpenAPI document generated from code (utoipa); TS client generated in CI and committed under `frontend/src/lib/api/`.
- Money in JSON: `{ "amount_minor": 9500, "currency": "KRW" }` — never floats.
- Entry creation requires an `Idempotency-Key` header so retries from flaky mobile networks never create duplicates.
- Errors: `{ "error": { "code": "...", "message": "...", "fields": {...} } }` with i18n-able codes.
- Pagination: cursor-based for entry lists.
- Export: one JSON file per user (accounts, counterparties, entries with postings and links, settings), each record carrying its stable UUID; import into an empty or existing ledger skips records whose UUID already exists, so re-importing never duplicates. CSV of entries offered for spreadsheets (read-only, not re-importable).

## 14. Testing strategy

1. **Domain unit tests** — every event constructor and validation rule.
2. **Scenario (golden) tests** — YAML files under `docs/scenarios/` (single source; the partner edits them there; template: `docs/scenarios/TEMPLATE.yaml`). The backend test runner reads that folder directly. The runner replays events and asserts balances, consumption, cash flow, receivables and net worth. Run against the domain layer and against a real Postgres.
3. **Property tests** — random sequences of valid events always leave every entry balanced and cash flow = change in cash balance.
4. **Database tests** — `sqlx::test` with a real Postgres: migrations, RLS isolation, balance trigger, idempotency.
5. **API tests** — auth flows, permissions, error formats.
6. **Frontend** — Vitest for logic; Playwright for the critical paths (sign up with invite, add expense, see it in reports) before the first release.
7. CI (GitHub Actions) on every push: `cargo fmt --check`, `cargo clippy -D warnings`, backend tests with a Postgres service, frontend typecheck/lint/test, OpenAPI client drift check.

## 15. Deployment and operations

- Backend: single Docker image; runs with Postgres and Caddy (automatic TLS) on **Oracle Cloud Always Free** (decided 2026-12-21): Ampere A1 (ARM64), currently up to 2 OCPU / 12 GB in total. The account's home region must be **South Korea Central (Seoul)** — Always Free A1 instances cannot be created in Chuncheon, and the home region cannot be changed later. Free A1 capacity is sometimes unavailable; fallback is Google Cloud e2-micro (free, 1 GB RAM, US regions). Images must be built for `linux/arm64`.
- Email: Resend free plan (3,000 emails/month, 100/day), sending from the product domain.
- Frontend: static build on Cloudflare Pages (or the same VPS).
- Backups: nightly `pg_dump`, encrypted, uploaded to object storage; a restore is tested before inviting friends and then periodically.
- Observability: structured logs via `tracing`; health endpoint; basic uptime check.
- Environments: local (Docker Compose) and production. A staging environment is optional while users are only friends.

## 16. Roadmap

0. Rules: partner answers spec §11.1 and writes scenarios (§14.2). Can run in parallel with steps 1–2.
1. Foundation: monorepo, Axum skeleton + health, Docker Postgres, migrations, CI, OpenAPI → TS client, frontend skeleton with theme switch and 4 languages.
2. Users: invites, email+password, Google, Kakao, sessions, RLS, user settings.
3. Ledger core: accounts, default categories (from the old spreadsheet), opening balances, all event types; all scenarios green.
4. Quick entry: mobile-first form, defaults, edit/void, "To confirm".
5. Reports: cash-flow table, consumption, balance sheet, drill-down.
6. Multi-currency: rate job, overrides, exchange entries, converted totals.
7. First release: PWA install, export/import, account deletion, privacy notice, backups, deploy, invite friends.
8. Then one at a time: budgets + bills + notifications → natural-language entry → receipt OCR → linked splits → forecast calendar → public sign-up.

## 17. Decisions and open items

**Decided 2026-12-21**
| Topic | Decision |
|---|---|
| Spec §11.1 Q1 — who uses it | Friends, each with a separate ledger; invite-only first, public later |
| Spec §11.1 Q2 — accounts in scope | Each user chooses accounts, start date and opening balances during onboarding |
| Spec §11.1 Q3 — categories | §7.1 default set; "Medical" added as a top-level category; Living costs keeps 5 children |
| Spec §11.1 Q4 — events exact in v1 | All events in spec §6 (§7.3 table) |
| Spec §11.1 Q5 — currencies | KRW, VND, CNY, USD; per-user base currency; daily rates (§12) |
| Spec §11.1 Q6 — storage | Cloud (Postgres on the server); cross-device by default |
| Spec §11.1 Q7 — disagreements | Financial rules: partner decides. Product and technology: Long decides. Each decision is recorded as a short file in `docs/decisions/NNNN-title.md` (context, decision, consequences) |
| Refund attribution | Month the refund arrives (§7.3) |
| Email | Resend free plan |
| Exchange rates | ExchangeRate-API Open Access (§12) |
| Hosting | Oracle Cloud Always Free, Seoul home region (§15) |

**Still open**
- Product name and domain. `cashflow.com` is already in use by a company. A domain is needed before production deploy (step 7): OAuth redirect URLs, Resend sending domain. Local development uses `localhost` and does not need it.
- LLM / OCR provider (deferred to phase 8; must fit the budget with per-user call limits).

## 18. Calls made by Claude (please review)

- Double-entry ledger (§5.1), in-house auth with vetted crates (§5.3), Vite SPA over Next.js (§5.4).
- Per-currency category accounts grouped by `category_key` (§7.1).
- Corrections replace postings in place with an audit trail instead of reversal entries (simpler for users; audit preserved).
- Idempotency keys on entry creation (§13).
- Documentation in English so coding agents and the partner can read it; user-facing UI is in four languages.
