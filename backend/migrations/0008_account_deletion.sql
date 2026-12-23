ALTER TABLE invites DROP CONSTRAINT invites_created_by_fkey;
ALTER TABLE invites ADD CONSTRAINT invites_created_by_fkey
    FOREIGN KEY (created_by) REFERENCES users (id) ON DELETE SET NULL;

-- Hard-deletes a user and every row they own while keeping audit_log append-only for cashflow_app.
CREATE FUNCTION delete_user_account(p_user_id uuid) RETURNS boolean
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
