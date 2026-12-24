-- After unlinking, a sender's new amount withdraws an update that the recipient has not applied
-- (decision 0012): the sender may now move a proposal from sender_updated back to accepted, as the
-- recipient does by declining the update. recipient_entry_id still cannot change on that step.
-- The rest of the function is as in 0016.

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
       OR (NEW.status = 'accepted' AND OLD.status NOT IN ('accepted', 'sender_updated')) THEN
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
