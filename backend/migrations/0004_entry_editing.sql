-- What an edit or a void changed; the app role can only add rows.
CREATE TABLE audit_log (
    id       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id  uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    entry_id uuid        NOT NULL,
    action   text        NOT NULL,
    before   jsonb       NOT NULL,
    after    jsonb       NOT NULL,
    -- Not now(), the start of the transaction: edits that wait for each other keep their order.
    at       timestamptz NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT audit_log_entry_fk
        FOREIGN KEY (user_id, entry_id) REFERENCES entries (user_id, id),
    CONSTRAINT audit_log_action_check CHECK (action IN ('edit', 'void'))
);
CREATE INDEX audit_log_entry_id_idx ON audit_log (entry_id);

ALTER TABLE audit_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_log FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON audit_log
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

GRANT SELECT, INSERT ON audit_log TO cashflow_app;

-- A refund has one purchase.
CREATE UNIQUE INDEX entry_links_from_key ON entry_links (from_entry_id);
