-- People who send in widgets.
CREATE TABLE accounts (
    -- Never used again, so that nobody inherits what was meant for a deleted account.
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL UNIQUE COLLATE NOCASE,
    salt       TEXT NOT NULL,
    -- Hashes. The browser already turned the password into a key that is slow to guess.
    password   TEXT NOT NULL,
    recovery   TEXT NOT NULL,
    blocked    INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
) STRICT;
-- Who is signed in: people in a browser (web), their dashboards (app) and the owner (admin).
CREATE TABLE sessions (
    id         INTEGER PRIMARY KEY,
    -- Of the token, so that nobody can sign in with what is in here.
    hash       TEXT NOT NULL UNIQUE,
    kind       TEXT NOT NULL CHECK (kind IN ('web', 'app', 'admin')),
    account_id INTEGER REFERENCES accounts (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX sessions_by_account ON sessions (account_id);
-- Dashboards that wait for their owner to confirm a code.
CREATE TABLE connections (
    hash       TEXT PRIMARY KEY,
    code       TEXT NOT NULL UNIQUE,
    account_id INTEGER REFERENCES accounts (id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL
) STRICT;
ALTER TABLE widgets ADD COLUMN account_id INTEGER REFERENCES accounts (id) ON DELETE CASCADE;
-- Why it was turned down. Without a reason and an approval, it still waits.
ALTER TABLE widgets ADD COLUMN refusal TEXT;
CREATE INDEX widgets_by_account ON widgets (account_id);
