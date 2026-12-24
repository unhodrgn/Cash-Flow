-- Step 8.4: consenting friend-to-friend counterparty links and approval-inbox split proposals
-- (decision 0012). Keeps strict per-user RLS isolation and double-entry integrity.

-- 1. Expand notifications.kind to include split lifecycle alerts.
ALTER TABLE notifications DROP CONSTRAINT notifications_kind_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_kind_check CHECK (
    kind IN (
        'bill_due', 'bill_overdue', 'budget_warning', 'budget_exceeded', 'daily_reminder',
        'split_received', 'split_updated', 'split_voided'
    )
);

-- 2. One-time 7-day invite links (stored only as SHA-256 hash).
CREATE TABLE counterparty_link_invites (
    id                     uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    code_hash              bytea       NOT NULL UNIQUE,
    sender_user_id         uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    sender_counterparty_id uuid        NOT NULL,
    expires_at             timestamptz NOT NULL,
    accepted_at            timestamptz NULL,
    revoked_at             timestamptz NULL,
    created_at             timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT counterparty_link_invites_cp_fk
        FOREIGN KEY (sender_user_id, sender_counterparty_id)
        REFERENCES counterparties (user_id, id)
);
CREATE INDEX counterparty_link_invites_active_idx
    ON counterparty_link_invites (sender_user_id, sender_counterparty_id)
    WHERE accepted_at IS NULL AND revoked_at IS NULL;

ALTER TABLE counterparty_link_invites ENABLE ROW LEVEL SECURITY;
ALTER TABLE counterparty_link_invites FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON counterparty_link_invites
    USING (sender_user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (sender_user_id = nullif(current_setting('app.user_id', true), '')::uuid);

GRANT SELECT, INSERT, UPDATE, DELETE ON counterparty_link_invites TO cashflow_app;

-- 3. Canonical bidirectional links between two consenting users' counterparties.
CREATE TABLE counterparty_links (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_a_id       uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    counterparty_a_id uuid      NOT NULL,
    user_b_id       uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    counterparty_b_id uuid      NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT counterparty_links_order_check CHECK (user_a_id < user_b_id),
    CONSTRAINT counterparty_links_pair_unique UNIQUE (user_a_id, user_b_id),
    CONSTRAINT counterparty_links_a_cp_unique UNIQUE (user_a_id, counterparty_a_id),
    CONSTRAINT counterparty_links_b_cp_unique UNIQUE (user_b_id, counterparty_b_id),
    CONSTRAINT counterparty_links_a_cp_fk
        FOREIGN KEY (user_a_id, counterparty_a_id)
        REFERENCES counterparties (user_id, id),
    CONSTRAINT counterparty_links_b_cp_fk
        FOREIGN KEY (user_b_id, counterparty_b_id)
        REFERENCES counterparties (user_id, id)
);

ALTER TABLE counterparty_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE counterparty_links FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON counterparty_links
    USING (nullif(current_setting('app.user_id', true), '')::uuid IN (user_a_id, user_b_id));

-- Created exclusively through accept_counterparty_link_invite().
GRANT SELECT, DELETE ON counterparty_links TO cashflow_app;

-- 4. Approval-inbox proposals for shared bills, loans, and repayments.
CREATE TABLE split_proposals (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    sender_user_id            uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    sender_entry_id           uuid        NOT NULL,
    sender_counterparty_id    uuid        NOT NULL,
    recipient_user_id         uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    recipient_counterparty_id uuid        NOT NULL,
    recipient_entry_id        uuid        NULL,
    proposed_kind             text        NOT NULL,
    occurred_on               date        NOT NULL,
    description               text        NOT NULL DEFAULT '',
    amount_minor              bigint      NOT NULL,
    currency                  char(3)     NOT NULL REFERENCES currencies,
    status                    text        NOT NULL DEFAULT 'pending',
    version                   integer     NOT NULL DEFAULT 1,
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT split_proposals_distinct_users_check CHECK (sender_user_id <> recipient_user_id),
    CONSTRAINT split_proposals_entry_recipient_unique UNIQUE (sender_entry_id, recipient_user_id),
    CONSTRAINT split_proposals_sender_entry_fk
        FOREIGN KEY (sender_user_id, sender_entry_id) REFERENCES entries (user_id, id),
    CONSTRAINT split_proposals_sender_cp_fk
        FOREIGN KEY (sender_user_id, sender_counterparty_id) REFERENCES counterparties (user_id, id),
    CONSTRAINT split_proposals_recipient_cp_fk
        FOREIGN KEY (recipient_user_id, recipient_counterparty_id) REFERENCES counterparties (user_id, id),
    CONSTRAINT split_proposals_recipient_entry_fk
        FOREIGN KEY (recipient_user_id, recipient_entry_id) REFERENCES entries (user_id, id),
    CONSTRAINT split_proposals_kind_check CHECK (
        proposed_kind IN ('expense_paid_by_friend', 'borrow', 'lend', 'collect', 'repay')
    ),
    CONSTRAINT split_proposals_amount_check
        CHECK (amount_minor > 0 AND amount_minor <= 1000000000000000),
    CONSTRAINT split_proposals_description_check CHECK (char_length(description) <= 500),
    CONSTRAINT split_proposals_version_check CHECK (version >= 1),
    CONSTRAINT split_proposals_status_check CHECK (
        status IN ('pending', 'accepted', 'declined', 'cancelled', 'sender_updated', 'sender_voided')
    ),
    CONSTRAINT split_proposals_status_entry_check CHECK (
        (status IN ('pending', 'declined') AND recipient_entry_id IS NULL)
        OR (status IN ('accepted', 'sender_updated', 'sender_voided') AND recipient_entry_id IS NOT NULL)
        OR status = 'cancelled'
    )
);
CREATE INDEX split_proposals_recipient_updated_idx
    ON split_proposals (recipient_user_id, updated_at DESC);
CREATE INDEX split_proposals_sender_updated_idx
    ON split_proposals (sender_user_id, updated_at DESC);
CREATE UNIQUE INDEX split_proposals_recipient_entry_unique
    ON split_proposals (recipient_user_id, recipient_entry_id)
    WHERE recipient_entry_id IS NOT NULL;

CREATE FUNCTION lock_split_proposal_columns() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  v_actor uuid := nullif(current_setting('app.user_id', true), '')::uuid;
BEGIN
  IF NEW.sender_user_id IS DISTINCT FROM OLD.sender_user_id
     OR NEW.recipient_user_id IS DISTINCT FROM OLD.recipient_user_id
     OR NEW.sender_entry_id IS DISTINCT FROM OLD.sender_entry_id
     OR NEW.sender_counterparty_id IS DISTINCT FROM OLD.sender_counterparty_id
     OR NEW.recipient_counterparty_id IS DISTINCT FROM OLD.recipient_counterparty_id THEN
    RAISE EXCEPTION 'split proposal identity columns are immutable' USING ERRCODE = '42501';
  END IF;

  IF v_actor = OLD.sender_user_id THEN
    IF NEW.recipient_entry_id IS DISTINCT FROM OLD.recipient_entry_id
       OR (NEW.status = 'accepted' AND OLD.status <> 'accepted') THEN
      RAISE EXCEPTION 'sender cannot accept or rewrite recipient entry' USING ERRCODE = '42501';
    END IF;
  ELSIF v_actor = OLD.recipient_user_id THEN
    IF NEW.proposed_kind IS DISTINCT FROM OLD.proposed_kind
       OR NEW.occurred_on IS DISTINCT FROM OLD.occurred_on
       OR NEW.description IS DISTINCT FROM OLD.description
       OR NEW.amount_minor IS DISTINCT FROM OLD.amount_minor
       OR NEW.currency IS DISTINCT FROM OLD.currency
       OR NEW.version IS DISTINCT FROM OLD.version THEN
      RAISE EXCEPTION 'recipient cannot modify sender proposal snapshot' USING ERRCODE = '42501';
    END IF;
  END IF;

  RETURN NEW;
END $$;

CREATE TRIGGER split_proposals_lock_identity
    BEFORE UPDATE ON split_proposals
    FOR EACH ROW EXECUTE FUNCTION lock_split_proposal_columns();

ALTER TABLE split_proposals ENABLE ROW LEVEL SECURITY;
ALTER TABLE split_proposals FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON split_proposals
    FOR SELECT
    USING (nullif(current_setting('app.user_id', true), '')::uuid IN (sender_user_id, recipient_user_id));
CREATE POLICY sender_insert ON split_proposals
    FOR INSERT
    WITH CHECK (
        sender_user_id = nullif(current_setting('app.user_id', true), '')::uuid
        AND EXISTS (
            SELECT 1 FROM counterparty_links l
            WHERE (l.user_a_id = LEAST(sender_user_id, recipient_user_id)
                   AND l.user_b_id = GREATEST(sender_user_id, recipient_user_id))
              AND (
                  (l.user_a_id = sender_user_id
                   AND l.counterparty_a_id = sender_counterparty_id
                   AND l.counterparty_b_id = recipient_counterparty_id)
                  OR (l.user_b_id = sender_user_id
                      AND l.counterparty_b_id = sender_counterparty_id
                      AND l.counterparty_a_id = recipient_counterparty_id)
              )
        )
    );
CREATE POLICY party_update ON split_proposals
    FOR UPDATE
    USING (nullif(current_setting('app.user_id', true), '')::uuid IN (sender_user_id, recipient_user_id))
    WITH CHECK (nullif(current_setting('app.user_id', true), '')::uuid IN (sender_user_id, recipient_user_id));

GRANT SELECT, INSERT, UPDATE ON split_proposals TO cashflow_app;

-- 5. Tightly-scoped SECURITY DEFINER helpers for cross-user invite handshake and notifications.
CREATE FUNCTION preview_counterparty_link_invite(p_code_hash bytea)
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
  WHERE i.code_hash = p_code_hash
    AND i.accepted_at IS NULL
    AND i.revoked_at IS NULL
    AND i.expires_at > now()
    AND i.sender_user_id <> v_viewer;
END;
$$;

REVOKE ALL ON FUNCTION preview_counterparty_link_invite(bytea) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION preview_counterparty_link_invite(bytea) TO cashflow_app;

CREATE FUNCTION accept_counterparty_link_invite(
    p_code_hash bytea,
    p_recipient_counterparty_id uuid
) RETURNS uuid
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_recipient uuid := nullif(current_setting('app.user_id', true), '')::uuid;
  v_invite counterparty_link_invites%ROWTYPE;
  v_sender_archived boolean;
  v_recipient_archived boolean;
  v_user_a uuid;
  v_cp_a uuid;
  v_user_b uuid;
  v_cp_b uuid;
  v_link_id uuid;
BEGIN
  IF v_recipient IS NULL THEN
    RAISE EXCEPTION 'unauthenticated' USING ERRCODE = '42501';
  END IF;

  SELECT * INTO v_invite
  FROM counterparty_link_invites
  WHERE code_hash = p_code_hash
  FOR UPDATE;

  IF NOT FOUND
     OR v_invite.accepted_at IS NOT NULL
     OR v_invite.revoked_at IS NOT NULL
     OR v_invite.expires_at <= now()
     OR v_invite.sender_user_id = v_recipient THEN
    RAISE EXCEPTION 'link_invite_invalid' USING ERRCODE = 'P0001';
  END IF;

  SELECT archived INTO v_sender_archived
  FROM counterparties
  WHERE id = v_invite.sender_counterparty_id AND user_id = v_invite.sender_user_id;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'link_invite_invalid' USING ERRCODE = 'P0001';
  END IF;

  SELECT archived INTO v_recipient_archived
  FROM counterparties
  WHERE id = p_recipient_counterparty_id AND user_id = v_recipient;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'not_found' USING ERRCODE = 'P0001';
  END IF;

  IF v_sender_archived OR v_recipient_archived THEN
    RAISE EXCEPTION 'archived' USING ERRCODE = 'P0001';
  END IF;

  IF v_invite.sender_user_id < v_recipient THEN
    v_user_a := v_invite.sender_user_id;
    v_cp_a   := v_invite.sender_counterparty_id;
    v_user_b := v_recipient;
    v_cp_b   := p_recipient_counterparty_id;
  ELSE
    v_user_a := v_recipient;
    v_cp_a   := p_recipient_counterparty_id;
    v_user_b := v_invite.sender_user_id;
    v_cp_b   := v_invite.sender_counterparty_id;
  END IF;

  IF EXISTS (
    SELECT 1 FROM counterparty_links
    WHERE (user_a_id = v_user_a AND user_b_id = v_user_b)
       OR (user_a_id = v_user_a AND counterparty_a_id = v_cp_a)
       OR (user_b_id = v_user_b AND counterparty_b_id = v_cp_b)
       OR (user_a_id = v_user_b AND counterparty_a_id = v_cp_b)
       OR (user_b_id = v_user_a AND counterparty_b_id = v_cp_a)
  ) THEN
    RAISE EXCEPTION 'already_linked' USING ERRCODE = 'P0001';
  END IF;

  INSERT INTO counterparty_links (user_a_id, counterparty_a_id, user_b_id, counterparty_b_id)
  VALUES (v_user_a, v_cp_a, v_user_b, v_cp_b)
  RETURNING id INTO v_link_id;

  UPDATE counterparty_link_invites SET accepted_at = now() WHERE id = v_invite.id;
  RETURN v_link_id;
END;
$$;

REVOKE ALL ON FUNCTION accept_counterparty_link_invite(bytea, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION accept_counterparty_link_invite(bytea, uuid) TO cashflow_app;

-- Never locks recipient's users row, avoiding AB-BA deadlocks during concurrent bilateral saves.
CREATE FUNCTION notify_split_recipient(
    p_proposal_id uuid,
    p_kind text,
    p_dedupe_key text,
    p_payload jsonb
) RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_sender uuid := nullif(current_setting('app.user_id', true), '')::uuid;
  v_recipient uuid;
BEGIN
  IF p_kind NOT IN ('split_received', 'split_updated', 'split_voided') THEN
    RAISE EXCEPTION 'invalid split notification kind' USING ERRCODE = '22023';
  END IF;

  SELECT recipient_user_id INTO v_recipient
  FROM split_proposals
  WHERE id = p_proposal_id AND sender_user_id = v_sender;

  IF NOT FOUND THEN
    RAISE EXCEPTION 'cannot notify for another sender proposal' USING ERRCODE = '42501';
  END IF;

  UPDATE notifications
  SET read_at = now()
  WHERE user_id = v_recipient
    AND read_at IS NULL
    AND kind IN ('split_received', 'split_updated', 'split_voided')
    AND payload->>'proposal_id' = p_proposal_id::text;

  INSERT INTO notifications (user_id, kind, dedupe_key, payload)
  VALUES (v_recipient, p_kind, p_dedupe_key, p_payload)
  ON CONFLICT (user_id, dedupe_key) DO UPDATE
  SET payload = EXCLUDED.payload, read_at = NULL;
END;
$$;

REVOKE ALL ON FUNCTION notify_split_recipient(uuid, text, text, jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION notify_split_recipient(uuid, text, text, jsonb) TO cashflow_app;

-- 6. Update account deletion to remove link invites, proposals, and links without touching peers' entries.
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
