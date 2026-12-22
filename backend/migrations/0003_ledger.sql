-- Foreign keys between user-owned tables are composite and start with user_id, because
-- foreign-key checks bypass RLS.
ALTER TABLE counterparties ADD CONSTRAINT counterparties_user_id_id_key UNIQUE (user_id, id);

CREATE TABLE accounts (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id         uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    name            text        NULL,
    kind            text        NOT NULL,
    category_key    text        NULL,
    parent_id       uuid        NULL,
    currency        char(3)     NOT NULL REFERENCES currencies,
    is_cash         boolean     NOT NULL DEFAULT false,
    counterparty_id uuid        NULL,
    opened_on       date        NULL,
    archived        boolean     NOT NULL DEFAULT false,
    sort_order      int         NOT NULL DEFAULT 0,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, id),
    UNIQUE (user_id, id, currency),
    -- Including the currency: a child category is in its parent's currency.
    CONSTRAINT accounts_parent_fk
        FOREIGN KEY (user_id, parent_id, currency) REFERENCES accounts (user_id, id, currency),
    CONSTRAINT accounts_counterparty_fk
        FOREIGN KEY (user_id, counterparty_id) REFERENCES counterparties (user_id, id),
    CONSTRAINT accounts_kind_check CHECK (kind IN (
        'bank', 'cash', 'wallet', 'deposit', 'other_asset', 'credit_card', 'loan',
        'receivable', 'payable', 'income', 'expense', 'equity')),
    -- The user's own accounts have a name and an opening date.
    CONSTRAINT accounts_own_check CHECK (
        CASE WHEN kind IN ('bank', 'cash', 'wallet', 'deposit', 'other_asset', 'credit_card', 'loan')
             THEN name IS NOT NULL AND char_length(name) BETWEEN 1 AND 50 AND opened_on IS NOT NULL
             ELSE opened_on IS NULL
        END),
    CONSTRAINT accounts_counterparty_check
        CHECK ((counterparty_id IS NOT NULL) = (kind IN ('receivable', 'payable'))),
    CONSTRAINT accounts_category_check
        CHECK ((category_key IS NOT NULL) = (kind IN ('income', 'expense', 'equity'))),
    CONSTRAINT accounts_cash_check CHECK (NOT is_cash OR kind IN ('bank', 'cash', 'wallet'))
);
CREATE UNIQUE INDEX accounts_category_unique
    ON accounts (user_id, kind, category_key, currency) WHERE category_key IS NOT NULL;
CREATE UNIQUE INDEX accounts_person_unique
    ON accounts (user_id, kind, counterparty_id, currency) WHERE counterparty_id IS NOT NULL;
-- A retried account creation must not double the opening balance.
CREATE UNIQUE INDEX accounts_name_key
    ON accounts (user_id, kind, name, currency) WHERE opened_on IS NOT NULL AND NOT archived;

CREATE TABLE entries (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id         uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    occurred_on     date        NOT NULL,
    event_type      text        NOT NULL,
    description     text        NOT NULL DEFAULT '',
    status          text        NOT NULL DEFAULT 'confirmed',
    idempotency_key text        NULL,
    request_hash    bytea       NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, id),
    CONSTRAINT entries_idempotency_key UNIQUE (user_id, idempotency_key),
    CONSTRAINT entries_status_check CHECK (status IN ('confirmed', 'to_confirm', 'void')),
    CONSTRAINT entries_idempotency_check
        CHECK ((idempotency_key IS NULL) = (request_hash IS NULL)),
    -- The constructor names in domain/events.rs.
    CONSTRAINT entries_event_type_check CHECK (event_type IN (
        'income', 'expense', 'card_payment', 'card_fee', 'transfer', 'lend', 'collect',
        'borrow', 'repay', 'shared_expense', 'pay_for', 'refund', 'deposit_paid',
        'deposit_returned', 'exchange', 'opening_balance', 'adjustment'))
);
CREATE INDEX entries_user_date_idx ON entries (user_id, occurred_on);

CREATE TABLE postings (
    id           uuid    PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id      uuid    NOT NULL REFERENCES users ON DELETE CASCADE,
    entry_id     uuid    NOT NULL,
    account_id   uuid    NOT NULL,
    amount_minor bigint  NOT NULL CONSTRAINT postings_amount_check CHECK (amount_minor <> 0),
    currency     char(3) NOT NULL,
    CONSTRAINT postings_entry_fk
        FOREIGN KEY (user_id, entry_id) REFERENCES entries (user_id, id),
    -- Including the currency: a posting is always in its account's currency.
    CONSTRAINT postings_account_fk
        FOREIGN KEY (user_id, account_id, currency) REFERENCES accounts (user_id, id, currency)
);
CREATE INDEX postings_entry_id_idx ON postings (entry_id);
CREATE INDEX postings_account_id_idx ON postings (account_id);

CREATE TABLE entry_links (
    user_id       uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    from_entry_id uuid NOT NULL,
    to_entry_id   uuid NOT NULL,
    kind          text NOT NULL CONSTRAINT entry_links_kind_check CHECK (kind = 'refund_of'),
    PRIMARY KEY (from_entry_id, to_entry_id, kind),
    CONSTRAINT entry_links_from_fk
        FOREIGN KEY (user_id, from_entry_id) REFERENCES entries (user_id, id),
    CONSTRAINT entry_links_to_fk
        FOREIGN KEY (user_id, to_entry_id) REFERENCES entries (user_id, id)
);
CREATE INDEX entry_links_to_entry_id_idx ON entry_links (to_entry_id);

CREATE FUNCTION check_entry_balance() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  -- Both ids: moving a posting to another entry must not leave the first one unbalanced.
  IF EXISTS (SELECT 1 FROM postings WHERE entry_id IN (NEW.entry_id, OLD.entry_id)
             GROUP BY entry_id, currency HAVING sum(amount_minor) <> 0) THEN
    RAISE EXCEPTION 'entry is not balanced' USING ERRCODE = 'check_violation', CONSTRAINT = 'postings_balanced';
  END IF;
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER postings_balanced AFTER INSERT OR UPDATE OR DELETE ON postings
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_entry_balance();

ALTER TABLE accounts ENABLE ROW LEVEL SECURITY;
ALTER TABLE accounts FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON accounts
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

ALTER TABLE entries ENABLE ROW LEVEL SECURITY;
ALTER TABLE entries FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON entries
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

ALTER TABLE postings ENABLE ROW LEVEL SECURITY;
ALTER TABLE postings FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON postings
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

ALTER TABLE entry_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE entry_links FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON entry_links
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

GRANT SELECT, INSERT, UPDATE, DELETE ON accounts, entries, postings, entry_links TO cashflow_app;
