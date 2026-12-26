CREATE TABLE accounts (
    id uuid PRIMARY KEY,
    -- In lower case, as the domain's Email makes it.
    email text NOT NULL UNIQUE CHECK (email = lower(email)),
    created_at timestamptz NOT NULL DEFAULT now()
);

-- Codes that were sent. They stay for an hour to count them.
CREATE TABLE sign_in_codes (
    challenge uuid PRIMARY KEY,
    email text NOT NULL,
    code_hash bytea NOT NULL,
    attempts int NOT NULL DEFAULT 0,
    used boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX sign_in_codes_email ON sign_in_codes (email, created_at);
CREATE INDEX sign_in_codes_created_at ON sign_in_codes (created_at);

CREATE TABLE sessions (
    -- Only the hash: whoever reads the database can't sign in with it.
    token_hash bytea PRIMARY KEY,
    account_id uuid NOT NULL REFERENCES accounts ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX sessions_account_id ON sessions (account_id);
CREATE INDEX sessions_last_used_at ON sessions (last_used_at);
