use crate::log_err::LogErr;
use crate::{
    chapter_storage::ChapterStorage,
    database::Database,
    model::{Manga, MangaId, MangaInformation, MangaState, SourceInformation},
    settings::{SearchViewMode, Settings},
    source::{keiyoushi::InvokeTimedOut, Source, SourceBackend},
    source_score::RequestOutcome,
    usecases::record_source_request,
};
use futures::{stream, stream::FuturesUnordered, StreamExt};
use log::warn;
use std::time::Instant;
use tokio::sync::Semaphore;
use tokio::time::timeout;
use tokio::time::Duration;
use tokio_util::sync::CancellationToken;

/// How many network sources (Aidoku, Mangayomi, LNReader) are searched at
/// the same time. To be tuned on the device.
pub const CONCURRENT_NETWORK_SEARCHES: usize = 12;
/// How many keiyoushi sources are searched at the same time. Each one runs
/// its own dexvm engine, which costs memory and CPU. To be tuned on the
/// device.
pub const CONCURRENT_KEIYOUSHI_SEARCHES: usize = 3;
/// Time limit of a source: `SEARCH_TIME_LIMIT_FACTOR` times the median of
/// its last `RESPONSE_TIMES_KEPT` response times, clamped to
/// `SEARCH_TIME_LIMIT_MIN_SECS`..`SEARCH_TIME_LIMIT_MAX_SECS`; the maximum
/// while a source has no response time yet.
const SEARCH_TIME_LIMIT_MIN_SECS: u64 = 15;
const SEARCH_TIME_LIMIT_MAX_SECS: u64 = 60;
const SEARCH_TIME_LIMIT_FACTOR: u32 = 3;
const RESPONSE_TIMES_KEPT: usize = 10;
const CONCURRENT_POSTER_DOWNLOADS: usize = 4;
const POSTER_DOWNLOAD_TIMEOUT_SECS: u64 = 10;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct SearchError {
    pub source_id: String,
    pub source_name: String,
    /// The error text, or `timeout` or `cloudflare` (a Cloudflare check is
    /// needed), which the plugin names in its own words.
    pub reason: String,
}

/// Puts the sources in the order of their rank (see `source_score`; best
/// first, equal ranks keep their order). With `skip_failing`, sources whose
/// last requests all failed are taken out and returned apart.
pub async fn order_sources_by_score(
    db: &Database,
    sources: Vec<Source>,
    skip_failing: bool,
) -> (Vec<Source>, Vec<SourceInformation>) {
    let scores = db.find_source_scores().await.unwrap_or_else(|e| {
        warn!("failed to read source scores: {e:#}");
        Default::default()
    });
    let score_of = |source: &Source| {
        scores
            .get(&source.manifest().info.id)
            .cloned()
            .unwrap_or_default()
    };

    let mut skipped = Vec::new();
    let mut kept: Vec<(f64, Source)> = Vec::new();
    for source in sources {
        let score = score_of(&source);
        if skip_failing && score.skipped {
            skipped.push(source.manifest().into());
        } else {
            kept.push((score.rank, source));
        }
    }
    kept.sort_by(|(a, _), (b, _)| b.total_cmp(a));

    (
        kept.into_iter().map(|(_, source)| source).collect(),
        skipped,
    )
}

/// What one source returned.
pub struct SourceSearchOutcome {
    pub source_information: SourceInformation,
    pub mangas: Vec<Manga>,
    pub error: Option<SearchError>,
    /// Whether the source has another page of results.
    pub has_next_page: bool,
}

/// Searches the given sources and hands each source's results to
/// `on_result` as soon as that source is done, in the order they finish.
///
/// Sources are started in the given order, limited by
/// [`CONCURRENT_NETWORK_SEARCHES`] and [`CONCURRENT_KEIYOUSHI_SEARCHES`].
/// Once `cancellation_token` is cancelled no further source is started;
/// sources already running finish (keiyoushi ones cannot be interrupted).
#[allow(clippy::too_many_arguments)]
pub async fn search_sources(
    sources: Vec<Source>,
    db: &Database,
    chapter_storage: &ChapterStorage,
    settings: &Settings,
    cancellation_token: CancellationToken,
    query: String,
    page: i32,
    mut on_result: impl FnMut(SourceSearchOutcome),
) {
    let network_slots = Semaphore::new(CONCURRENT_NETWORK_SEARCHES);
    let keiyoushi_slots = Semaphore::new(CONCURRENT_KEIYOUSHI_SEARCHES);
    let response_times = db.find_search_response_times().await.unwrap_or_else(|e| {
        warn!("failed to read search response times: {e:#}");
        Default::default()
    });
    let query = &query;
    let response_times = &response_times;
    let network_slots = &network_slots;
    let keiyoushi_slots = &keiyoushi_slots;

    let mut running: FuturesUnordered<_> = sources
        .into_iter()
        .map(|source| {
            let cancellation_token = cancellation_token.clone();
            async move {
                let is_keiyoushi = matches!(source.backend, SourceBackend::Keiyoushi(_));
                let slots = if is_keiyoushi {
                    keiyoushi_slots
                } else {
                    network_slots
                };
                let _slot = tokio::select! {
                    permit = slots.acquire() => permit.ok()?,
                    _ = cancellation_token.cancelled() => return None,
                };
                if cancellation_token.is_cancelled() {
                    return None;
                }

                let limit = search_time_limit(response_times.get(&source.manifest().info.id));
                let outcome = search_one_source(
                    &source,
                    limit,
                    db,
                    chapter_storage,
                    settings,
                    cancellation_token.child_token(),
                    query,
                    page,
                )
                .await;

                // A keiyoushi slot is only free once the engine has really
                // stopped, not when its call timed out.
                if let SourceBackend::Keiyoushi(keiyoushi) = &source.backend {
                    let keiyoushi = keiyoushi.clone();
                    crate::log_context::spawn_blocking(move || keiyoushi.wait_for_stale_workers())
                        .await
                        .log_err("waiting for keiyoushi workers");
                }

                Some(outcome)
            }
        })
        .collect();

    while let Some(outcome) = running.next().await {
        if let Some(outcome) = outcome {
            on_result(outcome);
        }
    }
}

/// The time limit of a source from its last response times (see
/// `SEARCH_TIME_LIMIT_FACTOR`).
fn search_time_limit(response_times: Option<&Vec<u32>>) -> Duration {
    let max = Duration::from_secs(SEARCH_TIME_LIMIT_MAX_SECS);
    let Some(times) = response_times.filter(|times| !times.is_empty()) else {
        return max;
    };
    let mut sorted = times.clone();
    sorted.sort_unstable();
    let middle = sorted.len() / 2;
    let median_millis = if sorted.len() % 2 == 0 {
        (sorted[middle - 1] + sorted[middle]) / 2
    } else {
        sorted[middle]
    };
    (Duration::from_millis(median_millis.into()) * SEARCH_TIME_LIMIT_FACTOR)
        .clamp(Duration::from_secs(SEARCH_TIME_LIMIT_MIN_SECS), max)
}

/// Searches one source within `limit`. Keiyoushi calls cannot be
/// interrupted from outside, so the engine worker gets the limit itself.
async fn fetch_search(
    source: &Source,
    limit: Duration,
    token: CancellationToken,
    query: &str,
    page: i32,
) -> Option<anyhow::Result<(Vec<crate::source::model::Manga>, bool)>> {
    if let SourceBackend::Keiyoushi(keiyoushi) = &source.backend {
        let keiyoushi = keiyoushi.clone();
        let query = query.to_string();
        let check = crate::cloudflare::CheckContext::of_task();
        let result = crate::log_context::spawn_blocking(move || {
            let _check = check.enter();
            keiyoushi.search_mangas_within(query, page, limit, 1)
        })
        .await
        .unwrap_or_else(|e| Err(anyhow::Error::new(e).context("keiyoushi search task failed")));
        return match result {
            Err(e) if e.is::<InvokeTimedOut>() => None,
            result => Some(result),
        };
    }
    crate::cloudflare::timeout(limit, source.search_mangas(token, query.to_string(), page))
        .await
        .ok()
}

#[allow(clippy::too_many_arguments)]
async fn search_one_source(
    source: &Source,
    limit: Duration,
    db: &Database,
    chapter_storage: &ChapterStorage,
    settings: &Settings,
    token: CancellationToken,
    query: &str,
    page: i32,
) -> SourceSearchOutcome {
    let source_information: SourceInformation = source.manifest().into();
    let source_id = source.manifest().info.id.clone();

    let started = Instant::now();
    let result = fetch_search(source, limit, token.clone(), query, page).await;
    let (outcome, reason) = match &result {
        Some(Ok(_)) => (RequestOutcome::Ok, None),
        Some(Err(e)) => (RequestOutcome::Error, Some(format!("{e:#}"))),
        None => (RequestOutcome::Timeout, Some("timeout".to_string())),
    };
    record_source_request(db, &source_id, outcome, reason.as_deref(), &token).await;
    if let Some(Ok((source_mangas, _))) = &result {
        let millis = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
        if let Err(e) = db
            .record_search_response_time(&source_id, millis, RESPONSE_TIMES_KEPT)
            .await
        {
            warn!("failed to record search response time of {source_id}: {e:#}");
        }
    }

    let (manga_informations, has_next_page, error): (Vec<MangaInformation>, bool, _) = match result
    {
        Some(Ok((source_mangas, has_next_page))) => {
            // LNReader plugins do not say whether there is another page:
            // assume there is when this one had results.
            let has_next_page = if matches!(source.backend, SourceBackend::LnReader(_)) {
                !source_mangas.is_empty()
            } else {
                has_next_page
            };
            (
                source_mangas
                    .into_iter()
                    .map(MangaInformation::from)
                    .collect(),
                has_next_page,
                None,
            )
        }
        Some(Err(e)) => {
            warn!("failed to search mangas from source {}: {:#}", source_id, e);
            (
                vec![],
                false,
                Some(SearchError {
                    source_id: source_id.clone(),
                    source_name: source_information.name.clone(),
                    // Shown by the plugin in its own words.
                    reason: if crate::cloudflare::is_check_needed(&e) {
                        "cloudflare".to_string()
                    } else {
                        format!("{e:#}")
                    },
                }),
            )
        }
        None => {
            token.cancel();
            (
                vec![],
                false,
                Some(SearchError {
                    source_id: source_id.clone(),
                    source_name: source_information.name.clone(),
                    reason: "timeout".to_string(),
                }),
            )
        }
    };

    // Write through to the database
    db.upsert_cached_manga_information(&manga_informations)
        .await
        .log_err("caching manga information");

    // Hits the source sent without a description get the one of their
    // details stored earlier, so the relevance order can look into it.
    let mut manga_informations = manga_informations;
    let undescribed: Vec<_> = manga_informations
        .iter()
        .filter(|info| info.description.is_none())
        .map(|info| info.id.clone())
        .collect();
    if !undescribed.is_empty() {
        if let Some(mut stored) = db
            .fetch_stored_descriptions(&undescribed)
            .await
            .log_ok("reading stored descriptions")
        {
            for info in manga_informations
                .iter_mut()
                .filter(|info| info.description.is_none())
            {
                info.description = stored.remove(&info.id);
            }
        }
    }

    if settings.search_view_mode != SearchViewMode::Base {
        // Download posters concurrently so cover/grid view can render them
        let poster_items: Vec<(MangaId, url::Url)> = manga_informations
            .iter()
            .filter_map(|info| {
                info.cover_url
                    .as_ref()
                    .map(|url| (info.id.clone(), url.clone()))
            })
            .collect();
        stream::iter(poster_items)
            .map(|(id, url)| {
                let chapter_storage = chapter_storage.clone();
                let source = source.clone();
                let token = token.clone();
                async move {
                    timeout(
                        Duration::from_secs(POSTER_DOWNLOAD_TIMEOUT_SECS),
                        chapter_storage.cached_poster(&token, &id, || {
                            source.get_image_request(url.clone(), None)
                        }),
                    )
                    .await
                    .map_err(anyhow::Error::from)
                    .and_then(|result| result)
                    .log_err(&format!(
                        "loading cover {url} of {}",
                        id.source_id().value()
                    ));
                }
            })
            .buffered(CONCURRENT_POSTER_DOWNLOADS)
            .collect::<Vec<_>>()
            .await;
    }

    // Unread chapters count, last read time and library state of each manga
    let manga_ids: Vec<_> = manga_informations.iter().map(|m| m.id.clone()).collect();
    let states = db
        .fetch_unread_chapter_counts_minimal(&manga_ids)
        .await
        .unwrap_or_default();
    let mangas = manga_informations
        .into_iter()
        .map(|information| {
            let (unread_chapters_count, last_read, in_library) = states
                .get(&information.id)
                .copied()
                .unwrap_or((None, None, false));
            Manga {
                source_information: source_information.clone(),
                information,
                state: MangaState::default(),
                unread_chapters_count,
                last_read,
                in_library,
                state_viewer: false,
            }
        })
        .collect();

    SourceSearchOutcome {
        source_information,
        mangas,
        error,
        has_next_page,
    }
}
