-- Linked again as another person (decision 0012). Each party may now also move only their own side
-- of a proposal, and only to their person of the current link between the two:
--   * the recipient while it stays pending, so that accepting uses the person who is linked now;
--   * the sender at any other status: it is the person their own entry contains now.
-- Moving both sides at once stays with the sender, for a pending result (0015).

CREATE OR REPLACE FUNCTION lock_split_proposal_columns() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  v_actor uuid := nullif(current_setting('app.user_id', true), '')::uuid;
  v_sender_moves boolean :=
    NEW.sender_counterparty_id IS DISTINCT FROM OLD.sender_counterparty_id;
  v_recipient_moves boolean :=
    NEW.recipient_counterparty_id IS DISTINCT FROM OLD.recipient_counterparty_id;
  v_sender_linked uuid;
  v_recipient_linked uuid;
  v_allowed boolean;
BEGIN
  IF NEW.sender_user_id IS DISTINCT FROM OLD.sender_user_id
     OR NEW.recipient_user_id IS DISTINCT FROM OLD.recipient_user_id
     OR NEW.sender_entry_id IS DISTINCT FROM OLD.sender_entry_id THEN
    RAISE EXCEPTION 'split proposal identity columns are immutable' USING ERRCODE = '42501';
  END IF;

  IF v_sender_moves OR v_recipient_moves THEN
    SELECT CASE WHEN l.user_a_id = OLD.sender_user_id
                THEN l.counterparty_a_id ELSE l.counterparty_b_id END,
           CASE WHEN l.user_a_id = OLD.sender_user_id
                THEN l.counterparty_b_id ELSE l.counterparty_a_id END
    INTO v_sender_linked, v_recipient_linked
    FROM public.counterparty_links l
    WHERE l.user_a_id = LEAST(OLD.sender_user_id, OLD.recipient_user_id)
      AND l.user_b_id = GREATEST(OLD.sender_user_id, OLD.recipient_user_id);

    v_allowed := CASE
      WHEN v_actor = OLD.sender_user_id THEN
        NEW.sender_counterparty_id = v_sender_linked
        AND CASE WHEN NEW.status = 'pending'
                 THEN NEW.recipient_counterparty_id = v_recipient_linked
                 ELSE NOT v_recipient_moves END
      WHEN v_actor = OLD.recipient_user_id THEN
        NOT v_sender_moves
        AND OLD.status = 'pending' AND NEW.status = 'pending'
        AND NEW.recipient_counterparty_id = v_recipient_linked
    END;
    -- NULL without a link or for any other actor.
    IF v_allowed IS NOT TRUE THEN
      RAISE EXCEPTION 'split proposal identity columns are immutable' USING ERRCODE = '42501';
    END IF;
  END IF;

  IF v_actor = OLD.sender_user_id THEN
    IF (NEW.recipient_entry_id IS DISTINCT FROM OLD.recipient_entry_id
        AND NOT (NEW.recipient_entry_id IS NULL
                 AND OLD.status = 'cancelled' AND NEW.status = 'pending'))
       OR (NEW.status = 'cancelled' AND OLD.status <> 'cancelled'
           AND OLD.recipient_entry_id IS NOT NULL)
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

-- Account deletion locks the user's row and then their proposals. A sender locks the proposals and
-- then, through the foreign key of the notification, the recipient's row: taking that same lock
-- first gives both the same order. KEY SHARE conflicts only with a deletion, never with a save.
CREATE FUNCTION lock_split_recipients(p_sender_entry_id uuid) RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
  v_sender uuid := nullif(current_setting('app.user_id', true), '')::uuid;
BEGIN
  PERFORM 1 FROM users u
  WHERE u.id IN (
    SELECT recipient_user_id FROM split_proposals
    WHERE sender_user_id = v_sender AND sender_entry_id = p_sender_entry_id
    UNION ALL
    SELECT CASE WHEN user_a_id = v_sender THEN user_b_id ELSE user_a_id END
    FROM counterparty_links
    WHERE v_sender IN (user_a_id, user_b_id)
  )
  FOR KEY SHARE OF u;
END;
$$;

REVOKE ALL ON FUNCTION lock_split_recipients(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION lock_split_recipients(uuid) TO cashflow_app;
