-- Hydrogen core schema. Timestamps are unix milliseconds.

CREATE TABLE kv (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;

CREATE TABLE users (
    id            INTEGER PRIMARY KEY,
    username      TEXT NOT NULL UNIQUE COLLATE NOCASE,
    display_name  TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    is_admin      INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL
);

CREATE TABLE sessions (
    token_hash BLOB PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE api_tokens (
    id           INTEGER PRIMARY KEY,
    user_id      INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    token_hash   BLOB NOT NULL UNIQUE,
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER
);

CREATE TABLE floors (
    id    TEXT PRIMARY KEY,
    name  TEXT NOT NULL,
    level INTEGER NOT NULL DEFAULT 0,
    icon  TEXT
) WITHOUT ROWID;

CREATE TABLE areas (
    id       TEXT PRIMARY KEY,
    name     TEXT NOT NULL,
    floor_id TEXT REFERENCES floors(id) ON DELETE SET NULL,
    icon     TEXT,
    sort     INTEGER NOT NULL DEFAULT 0
) WITHOUT ROWID;

CREATE TABLE devices (
    id           TEXT PRIMARY KEY,
    integration  TEXT NOT NULL,
    unique_id    TEXT NOT NULL,
    name         TEXT NOT NULL,
    manufacturer TEXT,
    model        TEXT,
    sw_version   TEXT,
    area_id      TEXT REFERENCES areas(id) ON DELETE SET NULL,
    created_at   INTEGER NOT NULL,
    UNIQUE (integration, unique_id)
) WITHOUT ROWID;

CREATE TABLE entities (
    id           TEXT PRIMARY KEY,
    integration  TEXT NOT NULL,
    unique_id    TEXT NOT NULL,
    device_id    TEXT REFERENCES devices(id) ON DELETE CASCADE,
    area_id      TEXT REFERENCES areas(id) ON DELETE SET NULL,
    kind         TEXT NOT NULL,
    name         TEXT NOT NULL,
    icon         TEXT,
    device_class TEXT,
    unit         TEXT,
    capabilities TEXT NOT NULL DEFAULT '{}',
    hidden       INTEGER NOT NULL DEFAULT 0,
    created_at   INTEGER NOT NULL,
    UNIQUE (integration, unique_id)
) WITHOUT ROWID;

-- Current state of every entity, restored on startup.
CREATE TABLE states (
    entity_id    TEXT PRIMARY KEY,
    value        TEXT NOT NULL,
    attributes   TEXT NOT NULL,
    last_changed INTEGER NOT NULL,
    last_updated INTEGER NOT NULL
) WITHOUT ROWID;

-- History: entities get a small integer key so history rows stay compact.
CREATE TABLE history_keys (
    id        INTEGER PRIMARY KEY,
    entity_id TEXT NOT NULL UNIQUE
);

-- Raw samples, kept 7 days. num is set for numeric states, txt otherwise.
CREATE TABLE history_raw (
    eid INTEGER NOT NULL,
    ts  INTEGER NOT NULL,
    num REAL,
    txt TEXT,
    PRIMARY KEY (eid, ts)
) WITHOUT ROWID;

-- 5-minute buckets, kept 90 days.
CREATE TABLE history_5m (
    eid  INTEGER NOT NULL,
    ts   INTEGER NOT NULL,
    mean REAL,
    min  REAL,
    max  REAL,
    last TEXT,
    PRIMARY KEY (eid, ts)
) WITHOUT ROWID;

-- Hourly buckets, kept forever.
CREATE TABLE history_1h (
    eid  INTEGER NOT NULL,
    ts   INTEGER NOT NULL,
    mean REAL,
    min  REAL,
    max  REAL,
    last TEXT,
    PRIMARY KEY (eid, ts)
) WITHOUT ROWID;
