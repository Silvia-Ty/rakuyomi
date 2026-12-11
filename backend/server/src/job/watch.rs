//! Whether the plugin still waits for a job. The plugin polls a job it
//! shows every few seconds; a job not polled for [`ABANDONED_AFTER`] has
//! been left (KOReader was closed or put in the background).
//!
//! The browser windows of Cloudflare checks met by a job in one source
//! belong to its watch: they close once the job is cancelled or left, and
//! no further one opens. The job itself goes on.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use super::State;

/// A job not polled for this long has been left.
const ABANDONED_AFTER: Duration = Duration::from_secs(30);

/// How often the jobs are looked at.
const CHECK_EVERY: Duration = Duration::from_secs(5);

pub struct Watch {
    /// Cancelled when the job is cancelled or left.
    token: CancellationToken,
    last_polled: Mutex<Instant>,
}

impl Watch {
    /// The watch of the job that `job_token` cancels.
    pub fn new(job_token: &CancellationToken) -> Self {
        Watch {
            token: job_token.child_token(),
            last_polled: Mutex::new(Instant::now()),
        }
    }

    /// The token to run the work of the job in one source with
    /// (`shared::cloudflare::with_window`): Cloudflare checks met in it may
    /// open browser windows until the job is cancelled or left.
    pub fn window_token(&self) -> CancellationToken {
        self.token.clone()
    }

    /// The plugin polled the job.
    pub fn polled(&self) {
        *self.last_polled.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }

    fn end_if_abandoned(&self) {
        let last_polled = *self.last_polled.lock().unwrap_or_else(|e| e.into_inner());
        if !self.token.is_cancelled() && last_polled.elapsed() > ABANDONED_AFTER {
            log::info!("a job was not polled for {ABANDONED_AFTER:?}; its browser windows close");
            self.token.cancel();
        }
    }
}

/// Ends the watch of the jobs the plugin no longer polls, for as long as
/// the server runs.
pub fn spawn_watchdog(state: &State) {
    let registry = state.job_registry.clone();
    shared::log_context::spawn(async move {
        let mut interval = tokio::time::interval(CHECK_EVERY);
        loop {
            interval.tick().await;
            for job in registry.lock().await.values() {
                if let Some(watch) = job.watch() {
                    watch.end_if_abandoned();
                }
            }
        }
    });
}
