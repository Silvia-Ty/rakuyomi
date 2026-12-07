-- The points of a source are replaced by the record of its last requests:
-- one character per request, oldest first, '1' failed and '0' succeeded,
-- and when a request last succeeded. Searches without results no longer
-- count against a source. The switches of the points go.
ALTER TABLE source_search_stats ADD COLUMN request_outcomes TEXT NOT NULL DEFAULT '';
ALTER TABLE source_search_stats ADD COLUMN last_success_at INTEGER NULL;
ALTER TABLE source_search_stats DROP COLUMN error_active;
ALTER TABLE source_search_stats DROP COLUMN error_ok_streak;
ALTER TABLE source_search_stats DROP COLUMN timeout_active;
ALTER TABLE source_search_stats DROP COLUMN timeout_ok_streak;
ALTER TABLE source_search_stats DROP COLUMN empty_count;
