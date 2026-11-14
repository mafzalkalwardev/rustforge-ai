-- One row per chat completion, so the chat UI can show what the server did.

CREATE TABLE IF NOT EXISTS request_logs (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id        TEXT,
    model             TEXT,
    tier              TEXT,
    route_reason      TEXT,
    stream            INTEGER NOT NULL DEFAULT 0,
    status            TEXT    NOT NULL,
    error             TEXT,
    duration_ms       INTEGER,
    prompt_chars      INTEGER,
    completion_chars  INTEGER,
    created_at        INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_request_logs_created ON request_logs (created_at);
CREATE INDEX IF NOT EXISTS idx_request_logs_session ON request_logs (session_id, id);
