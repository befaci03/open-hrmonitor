CREATE TABLE widgets (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    author      TEXT NOT NULL,
    description TEXT NOT NULL,
    tags        TEXT NOT NULL,
    code        INTEGER NOT NULL,
    approved    INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL,
    -- The whole widget file.
    file        TEXT NOT NULL
) STRICT;
CREATE INDEX widgets_by_state ON widgets (approved, created_at);
