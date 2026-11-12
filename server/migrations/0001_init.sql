-- RustForge AI initial schema.
--
-- All timestamps are stored as INTEGER unix epoch milliseconds so that they can
-- be compared numerically inside SQLite without relying on string collation.

CREATE TABLE IF NOT EXISTS sessions (
    id           TEXT    PRIMARY KEY,
    title        TEXT,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS messages (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id   TEXT    NOT NULL,
    role         TEXT    NOT NULL,
    content      TEXT    NOT NULL,
    model        TEXT,
    created_at   INTEGER NOT NULL,
    FOREIGN KEY (session_id) REFERENCES sessions (id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_messages_session ON messages (session_id, id);

CREATE TABLE IF NOT EXISTS scheduled_posts (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    platform      TEXT    NOT NULL,
    content       TEXT    NOT NULL,
    scheduled_for INTEGER NOT NULL,
    status        TEXT    NOT NULL DEFAULT 'pending',
    error         TEXT,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_scheduled_posts_due ON scheduled_posts (status, scheduled_for);

CREATE TABLE IF NOT EXISTS code_embeddings (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id   TEXT,
    repo         TEXT,
    path         TEXT    NOT NULL,
    symbol       TEXT,
    content      TEXT    NOT NULL,
    checksum     TEXT,
    created_at   INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_code_embeddings_path ON code_embeddings (path, symbol);

CREATE TABLE IF NOT EXISTS tool_invocations (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    tool_name    TEXT    NOT NULL,
    arguments    TEXT,
    result       TEXT,
    error        TEXT,
    duration_ms  INTEGER,
    created_at   INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_tool_invocations_created ON tool_invocations (created_at);
