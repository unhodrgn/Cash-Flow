-- The user's own categories, and the defaults they renamed or archived; the defaults are in
-- domain/categories.rs, so `parent_key` can name one and has no foreign key.
CREATE TABLE user_categories (
    user_id    uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    key        text        NOT NULL,
    kind       text        NOT NULL,
    parent_key text        NULL,
    -- NULL: a default with its translated name.
    name       text        NULL,
    archived   boolean     NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, key),
    CONSTRAINT user_categories_kind_check CHECK (kind IN ('income', 'expense')),
    CONSTRAINT user_categories_name_check CHECK (char_length(name) BETWEEN 1 AND 50)
);
CREATE UNIQUE INDEX user_categories_name_key
    ON user_categories (user_id, kind, name) WHERE name IS NOT NULL AND NOT archived;

ALTER TABLE user_categories ENABLE ROW LEVEL SECURITY;
ALTER TABLE user_categories FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON user_categories
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

GRANT SELECT, INSERT, UPDATE, DELETE ON user_categories TO cashflow_app;

-- A double tap must not add the same person twice.
CREATE UNIQUE INDEX counterparties_name_key ON counterparties (user_id, name) WHERE NOT archived;
