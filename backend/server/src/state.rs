use std::{collections::HashMap, path::PathBuf, sync::Arc};

use shared::{
    chapter_storage::ChapterStorage, database::Database, settings::Settings,
    source_manager::SourceManager,
};
use tokio::sync::{Mutex, Semaphore};
use tokio_util::sync::CancellationToken;

use axum::extract::FromRef;
use serde::Serialize;

use crate::job::State as JobState;

/// A shared log of startup warnings/errors to be displayed to the user via Lua.
#[derive(Clone)]
pub struct StartupLog {
    inner: Arc<Mutex<Vec<String>>>,
}

impl StartupLog {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub async fn push(&self, msg: String) {
        self.inner.lock().await.push(msg);
    }

    pub async fn drain(&self) -> Vec<String> {
        std::mem::take(&mut *self.inner.lock().await)
    }
}

impl Default for StartupLog {
    fn default() -> Self {
        Self::new()
    }
}

/// How far loading the installed sources has got. The server answers while
/// the sources load in the background, and `/health-check` reports this.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourcesLoadingState {
    Loading,
    Ready,
    Failed,
}

/// Shared [`SourcesLoadingState`], readable without waiting for the source
/// manager, which stays locked while the sources load.
#[derive(Clone)]
pub struct SourcesLoading {
    inner: Arc<std::sync::Mutex<SourcesLoadingState>>,
}

impl SourcesLoading {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(std::sync::Mutex::new(SourcesLoadingState::Loading)),
        }
    }

    pub fn get(&self) -> SourcesLoadingState {
        *self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn set(&self, state: SourcesLoadingState) {
        *self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = state;
    }
}

impl Default for SourcesLoading {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub struct State {
    pub source_manager: Arc<shared::tracked_mutex::TrackedMutex<SourceManager>>,
    pub database: Arc<Database>,
    pub chapter_storage: Arc<shared::tracked_mutex::TrackedMutex<ChapterStorage>>,
    pub settings: Arc<shared::tracked_mutex::TrackedMutex<Settings>>,
    pub settings_path: PathBuf,
    pub job_state: JobState,
    pub cancel_token_store: Arc<Mutex<HashMap<usize, CancellationToken>>>,
    pub download_semaphore: Arc<Semaphore>,
    pub startup_log: StartupLog,
    pub sources_loading: SourcesLoading,
}

impl FromRef<State> for JobState {
    fn from_ref(state: &State) -> Self {
        state.job_state.clone()
    }
}
