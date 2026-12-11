use crate::{job::State, AppError};
use anyhow::anyhow;
use axum::{
    extract::{Path, Query, State as StateExtractor},
    routing::{delete, get, post},
    Json, Router,
};
use serde::Deserialize;
use shared::{
    model::{ChapterId, MangaId, SourceId},
    source_collection::SourceCollection,
    usecases::fetch_manga_chapters_in_batch::Filter as ChaptersToDownloadFilter,
};
use std::collections::HashSet;
use uuid::Uuid;

use crate::job::dto::JobDetail;
use crate::job::state::RunningJob;
use crate::state::State as AppState;

use super::{
    download_chapter::DownloadChapterJob,
    download_scanlator_chapters::{DownloadScanlatorChaptersJob, ScanlatorFilter},
    download_unread_chapters::DownloadUnreadChaptersJob,
    refresh_library_chapters::RefreshLibraryChaptersJob,
    refresh_library_details::RefreshLibraryDetailsJob,
    search::SearchJob,
    state::Job,
};

pub fn routes() -> Router<AppState> {
    Router::<AppState>::new()
        .route("/jobs/download-chapter", post(create_download_chapter_job))
        .route(
            "/jobs/download-unread-chapters",
            post(create_download_unread_chapters_job),
        )
        .route(
            "/jobs/download-specific-chapters",
            post(create_download_specific_chapters_job),
        )
        .route(
            "/jobs/download-scanlator-chapters",
            post(create_download_scanlator_chapters_job),
        )
        .route(
            "/jobs/refresh-library-chapters",
            post(create_refresh_library_chapters_job),
        )
        .route(
            "/jobs/refresh-library-details",
            post(create_refresh_library_details_job),
        )
        .route("/jobs/search", post(create_search_job))
        .route("/jobs/{id}", get(get_job))
        .route("/jobs/{id}", delete(cancel_job))
}

#[derive(Deserialize)]
struct CreateDownloadChapterJobBody {
    source_id: String,
    manga_id: String,
    chapter_id: String,
    // chapter_num: Option<f64>,
    current_chapter_id: Option<String>,
}

impl From<CreateDownloadChapterJobBody> for ChapterId {
    fn from(value: CreateDownloadChapterJobBody) -> Self {
        ChapterId::from_strings(value.source_id, value.manga_id, value.chapter_id)
    }
}

async fn create_download_chapter_job(
    StateExtractor(AppState {
        database,
        settings,
        source_manager,
        chapter_storage,
        download_semaphore,
        ..
    }): StateExtractor<AppState>,
    StateExtractor(State { job_registry }): StateExtractor<State>,
    Json(body): Json<CreateDownloadChapterJobBody>,
) -> Result<Json<Uuid>, AppError> {
    let id = Uuid::now_v7();
    // let chapter_num = body.chapter_num;
    let chapter_storage = chapter_storage.lock().await.clone();
    let settings = settings.lock().await;
    let current_chapter_id = if let Some(v) = body.current_chapter_id.clone() {
        Some(ChapterId::from_strings(
            body.source_id.clone(),
            body.manga_id.clone(),
            v,
        ))
    } else {
        None
    };
    let job = DownloadChapterJob::spawn_new(
        source_manager,
        database,
        chapter_storage,
        body.into(),
        settings.concurrent_requests_pages.unwrap_or(4),
        settings.optimize_image,
        download_semaphore,
        settings.ram_storage_enabled,
        current_chapter_id,
        settings.chapter_title_format,
    );

    job_registry
        .lock()
        .await
        .insert(id, RunningJob::Chapter(job));

    Ok(Json(id))
}

#[derive(Deserialize)]
struct CreateDownloadUnreadChaptersJobBody {
    source_id: String,
    manga_id: String,
    amount: Option<usize>,
    langs: Option<Vec<String>>,
}

impl From<CreateDownloadUnreadChaptersJobBody> for MangaId {
    fn from(value: CreateDownloadUnreadChaptersJobBody) -> Self {
        MangaId::from_strings(value.source_id, value.manga_id)
    }
}

async fn create_download_unread_chapters_job(
    StateExtractor(AppState {
        source_manager,
        database,
        chapter_storage,
        settings,
        ..
    }): StateExtractor<AppState>,
    StateExtractor(State { job_registry }): StateExtractor<State>,
    Json(body): Json<CreateDownloadUnreadChaptersJobBody>,
) -> Result<Json<Uuid>, AppError> {
    let langs = body.langs.clone().unwrap_or_default();

    let filter = match body.amount {
        Some(amount) => ChaptersToDownloadFilter::NextUnreadChapters(amount),
        None => ChaptersToDownloadFilter::AllUnreadChapters,
    };
    let manga_id = MangaId::from(body);

    let chapter_storage = chapter_storage.lock().await.clone();
    let source = {
        let mut sm = source_manager.lock().await;
        // Downloading from a source being looked at installs it.
        sm.keep_preview(manga_id.source_id());
        sm.get_by_id(manga_id.source_id())
            .ok_or(AppError::SourceNotFound)?
            .clone()
    };
    let settings = settings.lock().await;

    let id = Uuid::now_v7();
    let job = DownloadUnreadChaptersJob::spawn_new(
        source,
        database,
        chapter_storage,
        manga_id,
        filter,
        langs,
        settings.concurrent_requests_pages.unwrap_or(4),
        settings.optimize_image,
        settings.chapter_title_format,
    );

    job_registry
        .lock()
        .await
        .insert(id, RunningJob::UnreadChapters(job));

    Ok(Json(id))
}

#[derive(Deserialize)]
struct CreateDownloadSpecificChaptersJobBody {
    source_id: String,
    manga_id: String,
    chapter_ranges: String,
    langs: Option<Vec<String>>,
}

impl From<CreateDownloadSpecificChaptersJobBody> for MangaId {
    fn from(value: CreateDownloadSpecificChaptersJobBody) -> Self {
        MangaId::from_strings(value.source_id, value.manga_id)
    }
}

async fn create_download_specific_chapters_job(
    StateExtractor(AppState {
        source_manager,
        database,
        chapter_storage,
        settings,
        ..
    }): StateExtractor<AppState>,
    StateExtractor(State { job_registry }): StateExtractor<State>,
    Json(body): Json<CreateDownloadSpecificChaptersJobBody>,
) -> Result<Json<Uuid>, AppError> {
    if body.chapter_ranges.trim().is_empty() {
        return Err(AppError::Other(anyhow::anyhow!(
            "chapter_ranges must not be empty"
        )));
    }

    let langs = body.langs.clone().unwrap_or_default();
    let filter = ChaptersToDownloadFilter::SpecificChapters(body.chapter_ranges.clone());
    let manga_id = MangaId::from(body);

    let chapter_storage = chapter_storage.lock().await.clone();
    let source = {
        let mut sm = source_manager.lock().await;
        // Downloading from a source being looked at installs it.
        sm.keep_preview(manga_id.source_id());
        sm.get_by_id(manga_id.source_id())
            .ok_or(AppError::SourceNotFound)?
            .clone()
    };
    let settings = settings.lock().await;

    let id = Uuid::now_v7();
    let job = DownloadUnreadChaptersJob::spawn_new(
        source,
        database,
        chapter_storage,
        manga_id,
        filter,
        langs,
        settings.concurrent_requests_pages.unwrap_or(4),
        settings.optimize_image,
        settings.chapter_title_format,
    );

    job_registry
        .lock()
        .await
        .insert(id, RunningJob::UnreadChapters(job));

    Ok(Json(id))
}

#[derive(Deserialize)]
struct CreateDownloadScanlatorChaptersJobBody {
    source_id: String,
    manga_id: String,
    scanlator: String,
    amount: Option<usize>,
    langs: Option<Vec<String>>,
}

impl From<CreateDownloadScanlatorChaptersJobBody> for MangaId {
    fn from(value: CreateDownloadScanlatorChaptersJobBody) -> Self {
        MangaId::from_strings(value.source_id, value.manga_id)
    }
}

async fn create_download_scanlator_chapters_job(
    StateExtractor(AppState {
        source_manager,
        database,
        chapter_storage,
        settings,
        ..
    }): StateExtractor<AppState>,
    StateExtractor(State { job_registry }): StateExtractor<State>,
    Json(body): Json<CreateDownloadScanlatorChaptersJobBody>,
) -> Result<Json<Uuid>, AppError> {
    let langs = body.langs.to_owned().unwrap_or_default();
    let scanlator_filter = ScanlatorFilter {
        amount: body.amount,
        scanlator: body.scanlator.to_owned(),
    };

    let manga_id = MangaId::from(body);

    let chapter_storage = chapter_storage.lock().await.clone();
    let source = {
        let mut sm = source_manager.lock().await;
        // Downloading from a source being looked at installs it.
        sm.keep_preview(manga_id.source_id());
        sm.get_by_id(manga_id.source_id())
            .ok_or(AppError::SourceNotFound)?
            .clone()
    };
    let settings = settings.lock().await;

    let id = Uuid::now_v7();
    let job = DownloadScanlatorChaptersJob::spawn_new(
        source,
        database,
        chapter_storage,
        manga_id,
        scanlator_filter,
        langs,
        settings.concurrent_requests_pages.unwrap_or(4),
        settings.optimize_image,
        settings.chapter_title_format,
    );

    job_registry
        .lock()
        .await
        .insert(id, RunningJob::ScanlatorChapters(job));

    Ok(Json(id))
}

async fn create_refresh_library_chapters_job(
    StateExtractor(AppState {
        source_manager,
        database,
        ..
    }): StateExtractor<AppState>,
    StateExtractor(State { job_registry }): StateExtractor<State>,
) -> Result<Json<Uuid>, AppError> {
    let id = Uuid::now_v7();
    let job = RefreshLibraryChaptersJob::spawn_new(source_manager, database);

    job_registry
        .lock()
        .await
        .insert(id, RunningJob::LibraryChapters(job));

    Ok(Json(id))
}

async fn create_refresh_library_details_job(
    StateExtractor(AppState {
        source_manager,
        database,
        chapter_storage,
        ..
    }): StateExtractor<AppState>,
    StateExtractor(State { job_registry }): StateExtractor<State>,
) -> Result<Json<Uuid>, AppError> {
    let id = Uuid::now_v7();
    let chapter_storage = chapter_storage.lock().await.clone();
    let job = RefreshLibraryDetailsJob::spawn_new(source_manager, database, chapter_storage);

    job_registry
        .lock()
        .await
        .insert(id, RunningJob::LibraryDetails(job));

    Ok(Json(id))
}

#[derive(Deserialize)]
struct GetJobParams {
    id: Uuid,
}

#[derive(Deserialize)]
struct GetJobQuery {
    /// For a search: how many mangas the plugin already has.
    since: Option<usize>,
}

async fn get_job(
    StateExtractor(State { job_registry }): StateExtractor<State>,
    Path(GetJobParams { id }): Path<GetJobParams>,
    Query(GetJobQuery { since }): Query<GetJobQuery>,
) -> Result<Json<JobDetail>, AppError> {
    let job = job_registry
        .lock()
        .await
        .remove(&id)
        .ok_or_else(|| anyhow!("couldn't find job"))?;

    let kind = job.kind();
    if let Some(watch) = job.watch() {
        watch.polled();
    }
    let (detail, incomplete_job) = JobDetail::from_job(job, since.unwrap_or(0)).await;
    log_finished_job(&id, kind, &detail);

    if let Some(incomplete_job) = incomplete_job {
        job_registry.lock().await.insert(id, incomplete_job);
    }

    Ok(Json(detail))
}

/// Writes how long a job took once the plugin gets its result. Job ids are
/// time-based (UUID v7), so the start time comes from the id itself.
fn log_finished_job(id: &Uuid, kind: &str, detail: &JobDetail) {
    let outcome = match detail {
        JobDetail::Pending(_) => return,
        JobDetail::Completed(_) => "done",
        JobDetail::Error(_) => "failed",
    };
    let elapsed_ms = id
        .get_timestamp()
        .and_then(|timestamp| {
            let (secs, nanos) = timestamp.to_unix();
            let started = std::time::UNIX_EPOCH + std::time::Duration::new(secs, nanos);
            std::time::SystemTime::now().duration_since(started).ok()
        })
        .map(|elapsed| elapsed.as_millis().to_string())
        .unwrap_or_else(|| "?".into());
    log::info!("job {kind} {id} {outcome} after {elapsed_ms} ms");
}

async fn cancel_job(
    StateExtractor(State { job_registry }): StateExtractor<State>,
    Path(GetJobParams { id }): Path<GetJobParams>,
) -> Result<Json<()>, AppError> {
    let mut job_registry = job_registry.lock().await;
    let job = job_registry
        .get(&id)
        .ok_or_else(|| anyhow!("couldn't find job"))?;

    match job {
        RunningJob::Chapter(job) => job.cancel().await?,
        RunningJob::UnreadChapters(job) => job.cancel().await?,
        RunningJob::ScanlatorChapters(job) => job.cancel().await?,
        RunningJob::LibraryChapters(job) => job.cancel().await?,
        RunningJob::LibraryDetails(job) => job.cancel().await?,
        RunningJob::Search(job) => {
            // A search is never fetched to completion and dropped like the
            // other jobs: cancelling it also deletes it.
            job.cancel();
            job.close_sources(&HashSet::new());
            job_registry.remove(&id);
        }
    };

    Ok(Json(()))
}

#[derive(Deserialize)]
struct CreateSearchJobBody {
    q: String,
    page: Option<i32>,
    /// Sources not to search.
    exclude: Option<Vec<String>>,
    /// Only search these sources (e.g. the ones that have another page).
    only: Option<Vec<String>>,
}

/// Starts a search over the installed sources. A search still running is
/// cancelled and deleted first: there is only ever one.
async fn create_search_job(
    StateExtractor(AppState {
        source_manager,
        database,
        chapter_storage,
        settings,
        ..
    }): StateExtractor<AppState>,
    StateExtractor(State { job_registry }): StateExtractor<State>,
    Json(CreateSearchJobBody {
        q,
        page,
        exclude,
        only,
    }): Json<CreateSearchJobBody>,
) -> Result<Json<Uuid>, AppError> {
    // Copies only: the search holds no lock while it runs.
    let chapter_storage = chapter_storage.lock().await.clone();
    let settings = settings.lock().await.clone();
    let sources: Vec<_> = {
        let source_manager = source_manager.lock().await;
        // Named sources are looked up by id, so a source being looked at
        // before installing it (not part of `sources()`) can be searched.
        let candidates = match &only {
            Some(only) => only
                .iter()
                .filter_map(|id| source_manager.get_by_id(&SourceId::new(id.clone())))
                .collect(),
            None => source_manager.sources(),
        };
        candidates
            .into_iter()
            .filter(|source| {
                let id = &source.manifest().info.id;
                !exclude.as_ref().is_some_and(|e| e.contains(id))
            })
            .cloned()
            .collect()
    };

    let page = page.unwrap_or(1).max(1);
    let mut job_registry = job_registry.lock().await;
    // A following page continues the search before: its hits are known.
    let seen = if page > 1 {
        job_registry
            .values()
            .find_map(|job| match job {
                RunningJob::Search(search) => Some(search.seen()),
                _ => None,
            })
            .unwrap_or_default()
    } else {
        HashSet::new()
    };
    // The sources searched again keep their programs open.
    let keep: HashSet<String> = sources
        .iter()
        .map(|source| source.manifest().info.id.clone())
        .collect();
    let closing = std::time::Instant::now();
    job_registry.retain(|_, job| match job {
        RunningJob::Search(search) => {
            search.cancel();
            search.close_sources(&keep);
            false
        }
        _ => true,
    });
    shared::log_context::record_step("end the search before", closing.elapsed());

    // Sources asked for by name are searched even when they do not work.
    let skip_failing = only.is_none();
    let id = Uuid::now_v7();
    let job = SearchJob::spawn_new(
        sources,
        skip_failing,
        database,
        chapter_storage,
        settings,
        q,
        page,
        seen,
    );
    job_registry.insert(id, RunningJob::Search(job));

    Ok(Json(id))
}
