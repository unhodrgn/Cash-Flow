-- Step 8.6: one-time hashed tokens for email verification and password reset (decision 0014).

CREATE TABLE email_tokens (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    kind       text        NOT NULL,
    token_hash bytea       NOT NULL UNIQUE,
    expires_at timestamptz NOT NULL,
    used_at    timestamptz NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT email_tokens_kind_check
        CHECK (kind IN ('verify_email', 'reset_password'))
);
CREATE INDEX email_tokens_user_kind_idx
    ON email_tokens (user_id, kind, created_at DESC);

-- Auth table (same category as sessions and oauth_identities; redeemed before login, no RLS).
GRANT SELECT, INSERT, UPDATE, DELETE ON email_tokens TO cashflow_app;

-- Update account deletion to also remove email_tokens.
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
  DELETE FROM email_tokens              WHERE user_id = p_user_id;
  DELETE FROM sessions                  WHERE user_id = p_user_id;
  DELETE FROM oauth_identities          WHERE user_id = p_user_id;
  DELETE FROM users                     WHERE id      = p_user_id;

  RETURN true;
END;
$$;

REVOKE ALL ON FUNCTION delete_user_account(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION delete_user_account(uuid) TO cashflow_app;
