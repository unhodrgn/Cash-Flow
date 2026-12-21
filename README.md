# Cash Flow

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
