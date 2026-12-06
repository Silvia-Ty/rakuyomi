use anyhow::{anyhow, Result};
use tokio::time::Duration;
use tokio_util::sync::CancellationToken;

use crate::{
    database::Database,
    model::{ChapterInformation, MangaId},
    source::Source,
    source_score::RequestOutcome,
    usecases::{failure_outcome, record_source_request},
};

pub async fn refresh_manga_chapters<'a>(
    token: &CancellationToken,
    db: &'a Database,
    source: &'a Source,
    id: &'a MangaId,
    seconds: u64,
) -> Result<Vec<ChapterInformation>> {
    let duration = Duration::from_secs(seconds);
    let child_token = token.child_token();

    let fetch_task = async {
        source
            .get_chapter_list(child_token.clone(), id.value().clone())
            .await
    };

    let source_id = id.source_id().value();
    let fresh_chapter_informations = match crate::cloudflare::timeout(duration, fetch_task).await {
        Ok(Ok(list)) => {
            // A manga without chapters means the source failed to read it.
            let (outcome, reason) = if list.is_empty() {
                (RequestOutcome::Error, Some("no chapters"))
            } else {
                (RequestOutcome::Ok, None)
            };
            record_source_request(db, source_id, outcome, reason, token).await;
            list.into_iter().map(From::from).collect::<Vec<_>>()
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
            return Err(anyhow!("timeout when refreshing chapters"));
        }
    };

    db.upsert_cached_chapter_informations(id, &fresh_chapter_informations)
        .await?;

    Ok(fresh_chapter_informations)
}
