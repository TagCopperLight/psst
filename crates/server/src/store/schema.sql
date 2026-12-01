CREATE TABLE IF NOT EXISTS messages (
    source TEXT NOT NULL,
    id TEXT NOT NULL,
    signer TEXT NOT NULL,
    payload TEXT NOT NULL,
    sig TEXT NOT NULL,
    key TEXT,
    time INTEGER NOT NULL,
    level TEXT NOT NULL,
    PRIMARY KEY (source, id)
) STRICT;
CREATE INDEX IF NOT EXISTS messages_by_key ON messages (source, key, time);
CREATE INDEX IF NOT EXISTS messages_by_time ON messages (time);
CREATE VIRTUAL TABLE IF NOT EXISTS messages_text USING fts5 (summary, body, content = '');
CREATE TABLE IF NOT EXISTS topics (
    source TEXT NOT NULL,
    key TEXT NOT NULL,
    state TEXT NOT NULL,
    level TEXT NOT NULL,
    news_time INTEGER NOT NULL,
    due INTEGER,
    acknowledged TEXT,
    forgotten INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (source, key)
) STRICT;
CREATE INDEX IF NOT EXISTS topics_by_due ON topics (due) WHERE due IS NOT NULL;
CREATE TABLE IF NOT EXISTS questions (
    source TEXT NOT NULL,
    id TEXT NOT NULL,
    key TEXT,
    time INTEGER NOT NULL,
    expires INTEGER,
    open INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (source, id)
) STRICT;
CREATE INDEX IF NOT EXISTS open_questions ON questions (source, key) WHERE open;
CREATE INDEX IF NOT EXISTS expiring_questions ON questions (expires) WHERE open AND expires IS NOT NULL;
CREATE TABLE IF NOT EXISTS outcomes (
    source TEXT NOT NULL,
    question TEXT NOT NULL,
    payload TEXT NOT NULL,
    sig TEXT NOT NULL,
    confirmed INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (source, question)
) STRICT;
