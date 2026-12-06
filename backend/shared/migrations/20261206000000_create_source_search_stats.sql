-- Per-source search statistics: the last response times (JSON array of
-- milliseconds, newest last) give each source its own search time limit;
-- the remaining columns hold the scoring switches of the source.
CREATE TABLE source_search_stats (
    source_id TEXT PRIMARY KEY NOT NULL,
    response_times TEXT NOT NULL DEFAULT '[]',
    error_active INTEGER NOT NULL DEFAULT 0,
    error_ok_streak INTEGER NOT NULL DEFAULT 0,
    timeout_active INTEGER NOT NULL DEFAULT 0,
    timeout_ok_streak INTEGER NOT NULL DEFAULT 0,
    empty_count INTEGER NOT NULL DEFAULT 0,
    details_opened_at INTEGER NULL
);
