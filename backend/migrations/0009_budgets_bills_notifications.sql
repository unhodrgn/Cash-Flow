-- Step 8.1: budgets, recurring bills, bill occurrences, in-app notifications,
-- and per-user daily reminder preferences.

ALTER TABLE users
    ADD COLUMN daily_reminder_enabled boolean NOT NULL DEFAULT false,
    ADD COLUMN daily_reminder_hour smallint NOT NULL DEFAULT 20
        CONSTRAINT users_daily_reminder_hour_check CHECK (daily_reminder_hour BETWEEN 0 AND 23);

CREATE TABLE budgets (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id         uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    category_key    text        NOT NULL,
    currency        char(3)     NOT NULL REFERENCES currencies,
    effective_month date        NOT NULL,
    amount_minor    bigint      NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, category_key, currency, effective_month),
    CONSTRAINT budgets_effective_month_check
        CHECK (effective_month = date_trunc('month', effective_month)::date),
    CONSTRAINT budgets_amount_check
        CHECK (amount_minor >= 0 AND amount_minor <= 1000000000000000)
);

CREATE TABLE recurring_bills (
    id                 uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id            uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    name               text        NOT NULL,
    category_key       text        NOT NULL,
    account_id         uuid        NULL,
    amount_minor       bigint      NOT NULL,
    currency           char(3)     NOT NULL REFERENCES currencies,
    frequency          text        NOT NULL,
    due_day            smallint    NOT NULL,
    next_due_on        date        NOT NULL,
    remind_days_before smallint    NOT NULL DEFAULT 3,
    active             boolean     NOT NULL DEFAULT true,
    note               text        NULL,
    created_at         timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, id),
    CONSTRAINT recurring_bills_name_check CHECK (char_length(name) BETWEEN 1 AND 50),
    CONSTRAINT recurring_bills_amount_check
        CHECK (amount_minor > 0 AND amount_minor <= 1000000000000000),
    CONSTRAINT recurring_bills_frequency_check
        CHECK (frequency IN ('weekly', 'monthly', 'quarterly', 'yearly')),
    CONSTRAINT recurring_bills_due_day_check CHECK (due_day BETWEEN 1 AND 31),
    CONSTRAINT recurring_bills_remind_check CHECK (remind_days_before BETWEEN 0 AND 30),
    CONSTRAINT recurring_bills_note_check CHECK (note IS NULL OR char_length(note) <= 200),
    -- MATCH SIMPLE skips the FK when account_id IS NULL and enforces (user, account, currency) otherwise.
    CONSTRAINT recurring_bills_account_fk
        FOREIGN KEY (user_id, account_id, currency) REFERENCES accounts (user_id, id, currency)
);
CREATE INDEX recurring_bills_user_due_idx ON recurring_bills (user_id, next_due_on) WHERE active;

CREATE TABLE bill_occurrences (
    id       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id  uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    bill_id  uuid        NOT NULL,
    due_on   date        NOT NULL,
    status   text        NOT NULL,
    entry_id uuid        NULL,
    acted_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, bill_id, due_on),
    CONSTRAINT bill_occurrences_bill_fk
        FOREIGN KEY (user_id, bill_id) REFERENCES recurring_bills (user_id, id) ON DELETE CASCADE,
    CONSTRAINT bill_occurrences_entry_fk
        FOREIGN KEY (user_id, entry_id) REFERENCES entries (user_id, id),
    CONSTRAINT bill_occurrences_status_check
        CHECK ((status = 'paid' AND entry_id IS NOT NULL) OR (status = 'skipped' AND entry_id IS NULL))
);

CREATE TABLE notifications (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    kind       text        NOT NULL,
    dedupe_key text        NOT NULL,
    payload    jsonb       NOT NULL,
    read_at    timestamptz NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, dedupe_key),
    CONSTRAINT notifications_kind_check CHECK (
        kind IN ('bill_due', 'bill_overdue', 'budget_warning', 'budget_exceeded', 'daily_reminder')
    )
);
CREATE INDEX notifications_user_created_idx ON notifications (user_id, created_at DESC);
CREATE INDEX notifications_user_unread_idx
    ON notifications (user_id, created_at DESC) WHERE read_at IS NULL;

ALTER TABLE budgets ENABLE ROW LEVEL SECURITY;
ALTER TABLE budgets FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON budgets
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

ALTER TABLE recurring_bills ENABLE ROW LEVEL SECURITY;
ALTER TABLE recurring_bills FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON recurring_bills
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

ALTER TABLE bill_occurrences ENABLE ROW LEVEL SECURITY;
ALTER TABLE bill_occurrences FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON bill_occurrences
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

ALTER TABLE notifications ENABLE ROW LEVEL SECURITY;
ALTER TABLE notifications FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON notifications
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

GRANT SELECT, INSERT, UPDATE, DELETE
    ON budgets, recurring_bills, bill_occurrences, notifications TO cashflow_app;

-- Hard-deletes a user and every row they own while keeping audit_log append-only for cashflow_app.
CREATE OR REPLACE FUNCTION delete_user_account(p_user_id uuid) RETURNS boolean
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
BEGIN
  IF p_user_id IS NULL
     OR p_user_id IS DISTINCT FROM nullif(current_setting('app.user_id', true), '')::uuid THEN
    RAISE EXCEPTION 'cannot delete another user' USING ERRCODE = '42501';
  END IF;

  PERFORM 1 FROM users WHERE id = p_user_id FOR UPDATE;

  DELETE FROM notifications    WHERE user_id = p_user_id;
  DELETE FROM bill_occurrences WHERE user_id = p_user_id;
  DELETE FROM recurring_bills  WHERE user_id = p_user_id;
  DELETE FROM budgets          WHERE user_id = p_user_id;
  DELETE FROM audit_log        WHERE user_id = p_user_id;
  DELETE FROM entry_links      WHERE user_id = p_user_id;
  DELETE FROM postings         WHERE user_id = p_user_id;
  DELETE FROM entries          WHERE user_id = p_user_id;
  UPDATE accounts SET parent_id = NULL WHERE user_id = p_user_id AND parent_id IS NOT NULL;
  DELETE FROM accounts         WHERE user_id = p_user_id;
  DELETE FROM counterparties   WHERE user_id = p_user_id;
  DELETE FROM user_categories  WHERE user_id = p_user_id;
  DELETE FROM fx_overrides     WHERE user_id = p_user_id;
  DELETE FROM sessions         WHERE user_id = p_user_id;
  DELETE FROM oauth_identities WHERE user_id = p_user_id;
  DELETE FROM users            WHERE id      = p_user_id;

  RETURN true;
END;
$$;

REVOKE ALL ON FUNCTION delete_user_account(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION delete_user_account(uuid) TO cashflow_app;
