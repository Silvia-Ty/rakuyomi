use std::{collections::HashMap, sync::Arc};

use shared::tracked_mutex::TrackedMutex;
use uuid::Uuid;

use crate::AppError;

use super::{
    download_chapter::DownloadChapterJob,
    download_scanlator_chapters::DownloadScanlatorChaptersJob,
    download_unread_chapters::DownloadUnreadChaptersJob,
    refresh_library_chapters::RefreshLibraryChaptersJob,
    refresh_library_details::RefreshLibraryDetailsJob, search::SearchJob,
};

pub enum JobState<Progress, Output, Error> {
    InProgress(Progress),
    Completed(Output),
    Errored(Error),
}

pub trait Job {
    type Progress;
    type Output;
    type Error;

    async fn cancel(&self) -> Result<(), AppError>;
    async fn poll(&self) -> JobState<Self::Progress, Self::Output, Self::Error>;
}

pub enum RunningJob {
    Chapter(DownloadChapterJob),
    UnreadChapters(DownloadUnreadChaptersJob),
    ScanlatorChapters(DownloadScanlatorChaptersJob),
    LibraryChapters(RefreshLibraryChaptersJob),
    LibraryDetails(RefreshLibraryDetailsJob),
    Search(SearchJob),
}

impl RunningJob {
    /// A short name of the job, for the log.
    pub fn kind(&self) -> &'static str {
        match self {
            RunningJob::Chapter(_) => "download-chapter",
            RunningJob::UnreadChapters(_) => "download-chapters",
            RunningJob::ScanlatorChapters(_) => "download-scanlator-chapters",
            RunningJob::LibraryChapters(_) => "refresh-library-chapters",
            RunningJob::LibraryDetails(_) => "refresh-library-details",
            RunningJob::Search(_) => "search",
        }
    }

    /// The watch of the job, see [`super::watch`]. The library jobs have none:
    /// they work over many sources and never open browser windows.
    pub fn watch(&self) -> Option<&super::watch::Watch> {
        match self {
            RunningJob::Chapter(job) => Some(job.watch()),
            RunningJob::UnreadChapters(job) => Some(job.watch()),
            RunningJob::ScanlatorChapters(job) => Some(job.watch()),
            RunningJob::LibraryChapters(_) | RunningJob::LibraryDetails(_) => None,
            RunningJob::Search(job) => Some(job.watch()),
        }
    }
}

#[derive(Clone)]
pub struct State {
    pub job_registry: Arc<TrackedMutex<HashMap<Uuid, RunningJob>>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            job_registry: Arc::new(TrackedMutex::new("job_registry", HashMap::new())),
        }
    }
}
