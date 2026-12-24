-- Step 8.4 review fixes (decision 0012):
-- 1. Hide invites whose sender counterparty was archived or already linked.
-- 2. Allow a sender who cancels a pending proposal to mark unread split alerts read.

CREATE OR REPLACE FUNCTION preview_counterparty_link_invite(p_code_hash bytea)
RETURNS TABLE (sender_display_name text, expires_at timestamptz)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_viewer uuid := nullif(current_setting('app.user_id', true), '')::uuid;
BEGIN
  IF v_viewer IS NULL THEN
    RETURN;
  END IF;

  RETURN QUERY
  SELECT u.display_name, i.expires_at
  FROM counterparty_link_invites i
  JOIN users u ON u.id = i.sender_user_id
  JOIN counterparties c
    ON c.user_id = i.sender_user_id AND c.id = i.sender_counterparty_id
  WHERE i.code_hash = p_code_hash
    AND i.accepted_at IS NULL
    AND i.revoked_at IS NULL
    AND i.expires_at > now()
    AND i.sender_user_id <> v_viewer
    AND NOT c.archived
    AND NOT EXISTS (
      SELECT 1 FROM counterparty_links l
      WHERE (l.user_a_id = LEAST(i.sender_user_id, v_viewer)
             AND l.user_b_id = GREATEST(i.sender_user_id, v_viewer))
         OR (l.user_a_id = i.sender_user_id AND l.counterparty_a_id = i.sender_counterparty_id)
         OR (l.user_b_id = i.sender_user_id AND l.counterparty_b_id = i.sender_counterparty_id)
    );
END;
$$;

REVOKE ALL ON FUNCTION preview_counterparty_link_invite(bytea) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION preview_counterparty_link_invite(bytea) TO cashflow_app;

CREATE FUNCTION clear_split_notifications(p_proposal_id uuid) RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_sender uuid := nullif(current_setting('app.user_id', true), '')::uuid;
  v_recipient uuid;
BEGIN
  SELECT recipient_user_id INTO v_recipient
  FROM split_proposals
  WHERE id = p_proposal_id AND sender_user_id = v_sender;

  IF NOT FOUND THEN
    RAISE EXCEPTION 'cannot clear notifications for another sender proposal' USING ERRCODE = '42501';
  END IF;

  UPDATE notifications
  SET read_at = now()
  WHERE user_id = v_recipient
    AND read_at IS NULL
    AND kind IN ('split_received', 'split_updated', 'split_voided')
    AND payload->>'proposal_id' = p_proposal_id::text;
END;
$$;

REVOKE ALL ON FUNCTION clear_split_notifications(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION clear_split_notifications(uuid) TO cashflow_app;
