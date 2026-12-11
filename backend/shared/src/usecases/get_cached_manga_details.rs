use std::path::PathBuf;

use anyhow::Result;
use tokio_util::sync::CancellationToken;

use crate::{chapter_storage::ChapterStorage, database::Database, model::MangaId, source::Source};

pub async fn get_cached_manga_details(
    token: &CancellationToken,
    db: &Database,
    chapter_storage: &ChapterStorage,
    source: &Source,
    id: MangaId,
) -> Result<Option<(crate::source::model::Manga, f64)>> {
    match db.find_cached_manga_details(&id).await? {
        Some((mut details, per_read)) => {
            if let Some(url) = &details.cover_url {
                // The details are shown without a cover when it cannot be
                // loaded (e.g. 403/404 from the image host); losing the
                // whole details page over the cover would be worse.
                match chapter_storage
                    .cached_poster(token, &id, || {
                        source.get_image_request(url.to_owned(), None)
                    })
                    .await
                {
                    Ok(output) => details.url = local_file_url(output),
                    Err(error) => log::warn!(
                        "couldn't load the cover of {:?}, showing the details without it: {error:#}",
                        id
                    ),
                }
            }

            Ok(Some((details, per_read)))
        }
        None => Ok(None),
    }
}

fn local_file_url(path: PathBuf) -> Option<url::Url> {
    if let Ok(url) = url::Url::from_file_path(&path) {
        return Some(url);
    }

    let canonical = match path.canonicalize() {
        Ok(canonical) => canonical,
        Err(error) => {
            log::warn!("couldn't resolve the cover path {path:?}: {error}");
            return None;
        }
    };

    url::Url::from_file_path(&canonical)
        .map_err(|_| log::warn!("couldn't convert the cover path {canonical:?} to a URL"))
        .ok()
}
