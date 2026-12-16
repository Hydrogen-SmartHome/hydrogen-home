CREATE TABLE automations (
    id             TEXT PRIMARY KEY,
    config         TEXT NOT NULL,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL,
    last_triggered INTEGER
) WITHOUT ROWID;

CREATE TABLE scenes (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    icon       TEXT,
    entities   TEXT NOT NULL,
    created_at INTEGER NOT NULL
) WITHOUT ROWID;
