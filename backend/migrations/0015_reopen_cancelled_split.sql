-- A friend taken out of a shared bill and added back gets the proposal again (decision 0012).
-- The sender may clear recipient_entry_id only when reopening a cancelled proposal. The sender
-- cannot see whether that entry is void, so only the recipient, who voids it in the same
-- transaction, may cancel a proposal that has one.
-- The sender may point a pending proposal (it has no recipient entry) at other counterparties, but
-- only at the two that are linked now: the same condition as in the sender_insert policy.

CREATE OR REPLACE FUNCTION lock_split_proposal_columns() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  v_actor uuid := nullif(current_setting('app.user_id', true), '')::uuid;
BEGIN
  IF NEW.sender_user_id IS DISTINCT FROM OLD.sender_user_id
     OR NEW.recipient_user_id IS DISTINCT FROM OLD.recipient_user_id
     OR NEW.sender_entry_id IS DISTINCT FROM OLD.sender_entry_id
     OR ((NEW.sender_counterparty_id IS DISTINCT FROM OLD.sender_counterparty_id
          OR NEW.recipient_counterparty_id IS DISTINCT FROM OLD.recipient_counterparty_id)
         AND NOT (v_actor IS NOT DISTINCT FROM OLD.sender_user_id
                  AND NEW.status = 'pending'
                  AND EXISTS (
                      SELECT 1 FROM public.counterparty_links l
                      WHERE (l.user_a_id = NEW.sender_user_id
                             AND l.counterparty_a_id = NEW.sender_counterparty_id
                             AND l.user_b_id = NEW.recipient_user_id
                             AND l.counterparty_b_id = NEW.recipient_counterparty_id)
                         OR (l.user_b_id = NEW.sender_user_id
                             AND l.counterparty_b_id = NEW.sender_counterparty_id
                             AND l.user_a_id = NEW.recipient_user_id
                             AND l.counterparty_a_id = NEW.recipient_counterparty_id)))) THEN
    RAISE EXCEPTION 'split proposal identity columns are immutable' USING ERRCODE = '42501';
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
