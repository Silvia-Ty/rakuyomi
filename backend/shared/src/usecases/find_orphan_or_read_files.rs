use std::path::PathBuf;

use anyhow::Result;

use crate::{chapter_storage::ChapterStorage, database::Database};

/// What the cleaner should look for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CleanerMode {
    /// Everything that is not part of the library or a playlist.
    Normal,
    /// Chapters that have been read, for mangas in the library or a playlist.
    Library,
    /// Every downloaded chapter and cover.
    All,
}

pub async fn find_orphan_or_read_files(
    db: &Database,
    chapter_storage: &ChapterStorage,
    mode: CleanerMode,
) -> Result<Vec<PathBuf>> {
    db.find_orphan_or_read_files(chapter_storage, mode).await
}
