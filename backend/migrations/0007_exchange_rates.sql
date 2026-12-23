-- The daily rates, each per 1 USD, so there is no row for USD. Not user data: no RLS.
CREATE TABLE fx_rates (
    rate_date date           NOT NULL,
    currency  char(3)        NOT NULL REFERENCES currencies,
    per_usd   numeric(20,10) NOT NULL,
    source    text           NOT NULL,
    PRIMARY KEY (rate_date, currency),
    CONSTRAINT fx_rates_currency_check CHECK (currency <> 'USD'),
    CONSTRAINT fx_rates_per_usd_check CHECK (per_usd > 0)
);
GRANT SELECT, INSERT ON fx_rates TO cashflow_app;

-- A user's own rate for a date: 1 `base` = `rate` `quote`.
CREATE TABLE fx_overrides (
    id         uuid           PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    uuid           NOT NULL REFERENCES users ON DELETE CASCADE,
    rate_date  date           NOT NULL,
    base       char(3)        NOT NULL REFERENCES currencies,
    quote      char(3)        NOT NULL REFERENCES currencies,
    rate       numeric(20,10) NOT NULL,
    created_at timestamptz    NOT NULL DEFAULT now(),
    CONSTRAINT fx_overrides_pair_check CHECK (base <> quote),
    CONSTRAINT fx_overrides_rate_check CHECK (rate > 0)
);
-- One per date and pair, whichever way round.
CREATE UNIQUE INDEX fx_overrides_pair_key
    ON fx_overrides (user_id, rate_date, least(base, quote), greatest(base, quote));

ALTER TABLE fx_overrides ENABLE ROW LEVEL SECURITY;
ALTER TABLE fx_overrides FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON fx_overrides
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

GRANT SELECT, INSERT, UPDATE, DELETE ON fx_overrides TO cashflow_app;
