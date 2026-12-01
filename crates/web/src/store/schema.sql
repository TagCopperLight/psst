PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;
CREATE TABLE IF NOT EXISTS devices (
    id BLOB PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    acts INTEGER NOT NULL,
    passkey TEXT NOT NULL,
    added INTEGER NOT NULL,
    used INTEGER NOT NULL,
    subscription TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS sessions (
    hash TEXT PRIMARY KEY,
    device BLOB NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    used INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS pairings (
    hash TEXT PRIMARY KEY,
    code TEXT NOT NULL UNIQUE,
    hint TEXT NOT NULL,
    expires INTEGER NOT NULL,
    name TEXT,
    acts INTEGER,
    approver TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS rules (
    id INTEGER PRIMARY KEY CHECK (id = 0),
    rules TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS cursor (
    id INTEGER PRIMARY KEY CHECK (id = 0),
    seq INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS seen_topics (
    source TEXT NOT NULL,
    key TEXT NOT NULL,
    seq INTEGER NOT NULL,
    level TEXT NOT NULL,
    acknowledged INTEGER NOT NULL,
    PRIMARY KEY (source, key)
) STRICT;
CREATE TABLE IF NOT EXISTS seen_questions (
    source TEXT NOT NULL,
    id BLOB NOT NULL,
    tag TEXT NOT NULL,
    PRIMARY KEY (source, id)
) STRICT;
CREATE TABLE IF NOT EXISTS outbox (
    id TEXT PRIMARY KEY,
    message TEXT NOT NULL
) STRICT;
