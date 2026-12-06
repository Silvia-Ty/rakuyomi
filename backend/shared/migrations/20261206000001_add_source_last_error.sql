-- The cause of the last failed request of a source, as shown in the error
-- list of the search.
ALTER TABLE source_search_stats ADD COLUMN last_error TEXT;
