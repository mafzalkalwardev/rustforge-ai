-- RustForge AI system memory / configuration table.
--
-- The table stores key/value facts that the agent must always know about
-- itself: who created the project, which organization it belongs to and which
-- ecosystem it is part of. The rows are seeded on start-up by
-- `rustforge_server::db::seed` so the knowledge survives restarts and can be
-- inspected with plain SQL.

CREATE TABLE IF NOT EXISTS system_memory (
    key        TEXT    PRIMARY KEY,
    value      TEXT    NOT NULL,
    category   TEXT    NOT NULL DEFAULT 'config',
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_system_memory_category ON system_memory (category);
