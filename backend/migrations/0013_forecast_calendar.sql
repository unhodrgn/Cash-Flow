-- Step 8.5: planned cash items for the forward-looking forecast calendar (decision 0013).

CREATE TABLE planned_cash_items (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id      uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    name         text        NOT NULL,
    direction    text        NOT NULL,
    amount_minor bigint      NOT NULL,
    currency     char(3)     NOT NULL REFERENCES currencies,
    frequency    text        NOT NULL,
    due_day      smallint    NOT NULL,
    next_on      date        NOT NULL,
    ends_on      date        NULL,
    active       boolean     NOT NULL DEFAULT true,
    note         text        NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT planned_cash_items_name_check
        CHECK (char_length(btrim(name)) BETWEEN 1 AND 50),
    CONSTRAINT planned_cash_items_direction_check
        CHECK (direction IN ('inflow', 'outflow')),
    CONSTRAINT planned_cash_items_amount_check
        CHECK (amount_minor > 0 AND amount_minor <= 1000000000000000),
    CONSTRAINT planned_cash_items_frequency_check
        CHECK (frequency IN ('once', 'weekly', 'monthly', 'quarterly', 'yearly')),
    CONSTRAINT planned_cash_items_due_day_check
        CHECK (due_day BETWEEN 1 AND 31),
    CONSTRAINT planned_cash_items_next_on_check
        CHECK (next_on BETWEEN DATE '1900-01-01' AND DATE '2100-12-31'),
    CONSTRAINT planned_cash_items_ends_on_check
        CHECK (ends_on IS NULL OR (ends_on >= next_on AND ends_on <= DATE '2100-12-31')),
    CONSTRAINT planned_cash_items_once_ends_check
        CHECK (frequency <> 'once' OR ends_on IS NULL),
    CONSTRAINT planned_cash_items_note_check
        CHECK (note IS NULL OR char_length(note) <= 200)
);
CREATE INDEX planned_cash_items_user_active_idx
    ON planned_cash_items (user_id, active, next_on);

ALTER TABLE planned_cash_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE planned_cash_items FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON planned_cash_items
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);
GRANT SELECT, INSERT, UPDATE, DELETE ON planned_cash_items TO cashflow_app;

-- Update account deletion to also remove planned_cash_items.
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

  DELETE FROM counterparty_link_invites WHERE sender_user_id = p_user_id;
  DELETE FROM split_proposals           WHERE sender_user_id = p_user_id OR recipient_user_id = p_user_id;
  DELETE FROM counterparty_links        WHERE user_a_id = p_user_id OR user_b_id = p_user_id;
  DELETE FROM ai_usage                  WHERE user_id = p_user_id;
  DELETE FROM notifications             WHERE user_id = p_user_id;
  DELETE FROM bill_occurrences          WHERE user_id = p_user_id;
  DELETE FROM recurring_bills           WHERE user_id = p_user_id;
  DELETE FROM planned_cash_items        WHERE user_id = p_user_id;
  DELETE FROM budgets                   WHERE user_id = p_user_id;
  DELETE FROM audit_log                 WHERE user_id = p_user_id;
  DELETE FROM entry_links               WHERE user_id = p_user_id;
  DELETE FROM postings                  WHERE user_id = p_user_id;
  DELETE FROM entries                   WHERE user_id = p_user_id;
  UPDATE accounts SET parent_id = NULL WHERE user_id = p_user_id AND parent_id IS NOT NULL;
  DELETE FROM accounts                  WHERE user_id = p_user_id;
  DELETE FROM counterparties            WHERE user_id = p_user_id;
  DELETE FROM user_categories           WHERE user_id = p_user_id;
  DELETE FROM fx_overrides              WHERE user_id = p_user_id;
  DELETE FROM sessions                  WHERE user_id = p_user_id;
  DELETE FROM oauth_identities          WHERE user_id = p_user_id;
  DELETE FROM users                     WHERE id      = p_user_id;

  RETURN true;
END;
$$;

REVOKE ALL ON FUNCTION delete_user_account(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION delete_user_account(uuid) TO cashflow_app;
