use shared::log_err::LogErr;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use shared::{
    chapter_storage::ChapterStorage,
    database::Database,
    settings::{SearchViewMode, Settings},
    source::Source,
    usecases::{
        order_sources_by_score,
        search_mangas::{SearchError, SourceSearchOutcome},
        search_sources,
    },
};
use tokio_util::sync::CancellationToken;

use super::watch::Watch;

use crate::model::{resolve_manga_covers, Manga, SourceInformation};

#[derive(Default)]
struct Status {
    total: usize,
    done: usize,
    /// Already serialized: kept until the job is deleted, sent from `since` on.
    mangas: Vec<serde_json::Value>,
    errors: Vec<SearchError>,
    /// Ids of the sources that said they have another page.
    more_sources: Vec<String>,
    /// Sources left out because their last requests all failed (see `source_score`).
    skipped: Vec<serde_json::Value>,
    finished: bool,
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SearchState {
    Running,
    Finished,
    Cancelled,
}

/// What the plugin gets on each poll: only the mangas from `since` on, the
/// rest in full (they stay small).
#[derive(Serialize)]
pub struct SearchProgress {
    pub state: SearchState,
    /// Sources done so far.
    pub done: usize,
    /// Sources to search.
    pub total: usize,
    /// Index of the first manga in `mangas` within all results.
    pub since: usize,
    pub mangas: Vec<serde_json::Value>,
    pub errors: Vec<SearchError>,
    pub more_sources: Vec<String>,
    pub skipped: Vec<serde_json::Value>,
}

/// A search over many sources that runs in the background. Results are
/// kept in the job until it is deleted, so a poll that got lost on the way
/// can simply be repeated with the same `since`.
pub struct SearchJob {
    cancellation_token: CancellationToken,
    watch: Watch,
    status: Arc<Mutex<Status>>,
}

impl SearchJob {
    /// Starts searching `sources`, which the caller has already copied out
    /// of the server state: the job holds no lock while it runs. The
    /// sources start in the order of their score; with `skip_failing`
    /// sources that do not work at all are left out and listed.
    pub fn spawn_new(
        sources: Vec<Source>,
        skip_failing: bool,
        database: Arc<Database>,
        chapter_storage: ChapterStorage,
        settings: Settings,
        query: String,
        page: i32,
    ) -> Self {
        let cancellation_token = CancellationToken::new();
        let watch = Watch::new(&cancellation_token);
        let status = Arc::new(Mutex::new(Status {
            total: sources.len(),
            ..Default::default()
        }));

        let token = cancellation_token.clone();
        let window_token = watch.window_token();
        let task_status = status.clone();
        tokio::spawn(async move {
            let resolve_covers = settings.search_view_mode != SearchViewMode::Base;
            let (sources, skipped) = order_sources_by_score(&database, sources, skip_failing).await;
            {
                let mut status = task_status.lock().unwrap_or_else(|e| e.into_inner());
                status.total = sources.len();
                status.skipped = skipped
                    .into_iter()
                    .filter_map(|source| {
                        serde_json::to_value(SourceInformation::from(source))
                            .log_ok("serializing skipped source")
                    })
                    .collect();
            }
            let in_one_source = sources.len() == 1;
            let search = search_sources(
                sources,
                &database,
                &chapter_storage,
                &settings,
                token,
                query,
                page,
                |outcome: SourceSearchOutcome| {
                    let SourceSearchOutcome {
                        source_information,
                        mut mangas,
                        error,
                        has_next_page,
                    } = outcome;
                    if resolve_covers {
                        resolve_manga_covers(&mut mangas, &chapter_storage);
                    }
                    let mut status = task_status.lock().unwrap_or_else(|e| e.into_inner());
                    status.done += 1;
                    if has_next_page {
                        status
                            .more_sources
                            .push(source_information.id.value().clone());
                    }
                    if let Some(error) = error {
                        status.errors.push(error);
                    }
                    status.mangas.extend(mangas.into_iter().filter_map(|m| {
                        serde_json::to_value(Manga::from(m)).log_ok("serializing manga")
                    }));
                },
            );
            // Browser windows only open when a single source is searched (a
            // skipped source tapped, or the next page of one source).
            if in_one_source {
                shared::cloudflare::with_window(window_token, search).await;
            } else {
                shared::cloudflare::without_window(search).await;
            }
            task_status
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .finished = true;
        });

        Self {
            cancellation_token,
            watch,
            status,
        }
    }

    pub fn watch(&self) -> &Watch {
        &self.watch
    }

    /// Stops starting further sources.
    pub fn cancel(&self) {
        self.cancellation_token.cancel();
    }

    /// The state of the search with the mangas from `since` on.
    pub fn progress(&self, since: usize) -> SearchProgress {
        let status = self.status.lock().unwrap_or_else(|e| e.into_inner());
        let state = if status.finished {
            SearchState::Finished
        } else if self.cancellation_token.is_cancelled() {
            SearchState::Cancelled
        } else {
            SearchState::Running
        };
        let since = since.min(status.mangas.len());
        SearchProgress {
            state,
            done: status.done,
            total: status.total,
            since,
            mangas: status.mangas[since..].to_vec(),
            errors: status.errors.clone(),
            more_sources: status.more_sources.clone(),
            skipped: status.skipped.clone(),
        }
    }
}
