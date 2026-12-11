-- The sources marked as favorite by hand. A favorite counts as used: the
-- search asks it first, and removing it asks for a confirmation.
CREATE TABLE source_favorites (
    source_id TEXT PRIMARY KEY NOT NULL
) STRICT;
