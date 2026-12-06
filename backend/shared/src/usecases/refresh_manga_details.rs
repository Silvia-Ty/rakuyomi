use anyhow::{anyhow, Result};
use tokio::time::Duration;
use tokio_util::sync::CancellationToken;

use crate::{
    chapter_storage::ChapterStorage,
    database::Database,
    log_err::LogErr,
    model::MangaId,
    source::{model::PublishingStatus, Source},
    source_score::RequestOutcome,
    usecases::{failure_outcome, record_source_request},
};

pub async fn refresh_manga_details(
    token: &CancellationToken,
    db: &Database,
    chapter_storage: &ChapterStorage,
    source: &Source,
    id: &MangaId,
    seconds: u64,
) -> Result<PublishingStatus> {
    let duration = Duration::from_secs(seconds);

    let child_token = token.child_token();

    let fetch_task = async {
        source
            .get_manga_details(child_token.clone(), id.value().clone())
            .await
    };

    let source_id = id.source_id().value();
    let manga_details = match crate::cloudflare::timeout(duration, fetch_task).await {
        Ok(Ok(manga)) => {
            record_source_request(db, source_id, RequestOutcome::Ok, None, token).await;
            manga
        }

        Ok(Err(e)) => {
            let reason = format!("{e:#}");
            record_source_request(db, source_id, failure_outcome(&e), Some(&reason), token).await;
            return Err(e.context("source error"));
        }

        Err(_) => {
            record_source_request(
                db,
                source_id,
                RequestOutcome::Timeout,
                Some("timeout"),
                token,
            )
            .await;
            child_token.cancel();
            return Err(anyhow!("timeout when refreshing manga details"));
        }
    };

    db.upsert_cached_manga_details(id, &manga_details).await?;

    // The details stand without their cover: a cover that cannot be loaded
    // is logged with its cause, as for the covers of a search.
    if let Some(url) = &manga_details.cover_url {
        chapter_storage
            .cached_poster(token, id, || source.get_image_request(url.to_owned(), None))
            .await
            .log_err(&format!("loading cover {url} of {}", source_id));
    }

    Ok(manga_details.status)
}
