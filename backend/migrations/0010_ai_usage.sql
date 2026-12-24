-- Step 8.2: per-user daily AI usage quota for natural-language entry parsing
-- (and later receipt OCR in Step 8.3).

CREATE TABLE ai_usage (
    user_id    uuid    NOT NULL REFERENCES users ON DELETE CASCADE,
    usage_date date    NOT NULL,
    count      integer NOT NULL DEFAULT 0 CONSTRAINT ai_usage_count_check CHECK (count >= 0),
    PRIMARY KEY (user_id, usage_date)
);

ALTER TABLE ai_usage ENABLE ROW LEVEL SECURITY;
ALTER TABLE ai_usage FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON ai_usage
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

GRANT SELECT, INSERT, UPDATE, DELETE ON ai_usage TO cashflow_app;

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

  DELETE FROM ai_usage         WHERE user_id = p_user_id;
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
