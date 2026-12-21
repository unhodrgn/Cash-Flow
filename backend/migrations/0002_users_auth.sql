DO $$ BEGIN
  CREATE ROLE cashflow_app NOLOGIN;
EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL;
END $$;

CREATE TABLE users (
    id             uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    email          citext      UNIQUE NULL,
    email_verified boolean     NOT NULL DEFAULT false,
    password_hash  text        NULL,
    display_name   text        NOT NULL CHECK (char_length(display_name) BETWEEN 1 AND 50),
    locale         text        NOT NULL CHECK (locale IN ('vi', 'ko', 'en', 'zh')),
    base_currency  char(3)     NOT NULL REFERENCES currencies,
    timezone       text        NOT NULL,
    created_at     timestamptz NOT NULL DEFAULT now(),
    deleted_at     timestamptz NULL
);

CREATE TABLE sessions (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id      uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    token_hash   bytea       NOT NULL UNIQUE,
    created_at   timestamptz NOT NULL DEFAULT now(),
    expires_at   timestamptz NOT NULL,
    last_seen_at timestamptz NOT NULL,
    user_agent   text        NULL
);
CREATE INDEX sessions_user_id_idx ON sessions (user_id);

CREATE TABLE invites (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    code_hash  bytea       NOT NULL UNIQUE,
    created_by uuid        NULL REFERENCES users,
    max_uses   int         NOT NULL CHECK (max_uses > 0),
    used_count int         NOT NULL DEFAULT 0,
    expires_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE oauth_identities (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id          uuid        NOT NULL REFERENCES users ON DELETE CASCADE,
    provider         text        NOT NULL CHECK (provider IN ('google', 'kakao')),
    provider_user_id text        NOT NULL,
    email            citext      NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (provider, provider_user_id)
);

CREATE TABLE counterparties (
    id       uuid    PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id  uuid    NOT NULL REFERENCES users ON DELETE CASCADE,
    name     text    NOT NULL,
    note     text    NULL,
    archived boolean NOT NULL DEFAULT false
);

ALTER TABLE counterparties ENABLE ROW LEVEL SECURITY;
ALTER TABLE counterparties FORCE ROW LEVEL SECURITY;
CREATE POLICY user_isolation ON counterparties
    USING (user_id = nullif(current_setting('app.user_id', true), '')::uuid)
    WITH CHECK (user_id = nullif(current_setting('app.user_id', true), '')::uuid);

GRANT USAGE ON SCHEMA public TO cashflow_app;
GRANT SELECT ON currencies TO cashflow_app;
GRANT SELECT, INSERT, UPDATE, DELETE
    ON users, sessions, invites, oauth_identities, counterparties TO cashflow_app;
