CREATE TABLE IF NOT EXISTS queue (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    signer TEXT NOT NULL,
    id TEXT NOT NULL,
    frame TEXT NOT NULL,
    UNIQUE (kind, signer, id)
) STRICT;
CREATE TABLE IF NOT EXISTS sources (name TEXT PRIMARY KEY) STRICT;
CREATE TABLE IF NOT EXISTS outcomes (
    source TEXT NOT NULL,
    question TEXT NOT NULL,
    payload TEXT NOT NULL,
    sig TEXT NOT NULL,
    PRIMARY KEY (source, question)
) STRICT;
