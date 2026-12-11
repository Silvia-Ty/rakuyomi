//! What a log line belongs to, and the debug switch.
//!
//! Every request of the plugin, and every job it starts, runs in a
//! [`Context`] with a short id (`p12`, `job-3fa2`). Log lines written inside
//! it carry the id, so the work one tap caused can be followed through the
//! log. The context also collects how long the steps of the work took
//! (waiting for a lock, a call into a source, a network request), so a slow
//! request can say where the time went.
//!
//! The context follows async code through [`scope`], tasks started with
//! [`spawn`] and blocking code started with [`spawn_blocking`]. Code that runs
//! on its own threads takes it along with [`current`] and [`enter`].

use std::cell::RefCell;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Steps kept per context; a long job keeps its first ones.
const MAX_STEPS: usize = 100;

static DEBUG: AtomicBool = AtomicBool::new(false);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Whether the debug mode is on: everything is logged.
pub fn debug() -> bool {
    DEBUG.load(Ordering::Relaxed)
}

/// Turns the debug mode on or off.
pub fn set_debug(enabled: bool) {
    DEBUG.store(enabled, Ordering::Relaxed);
}

/// The work one log line belongs to.
pub struct Context {
    id: String,
    started: Instant,
    steps: Mutex<Steps>,
}

#[derive(Default)]
struct Steps {
    kept: Vec<(String, Duration)>,
    dropped: usize,
}

impl Context {
    /// A context with the given id.
    pub fn new(id: impl Into<String>) -> Arc<Self> {
        Arc::new(Self {
            id: id.into(),
            started: Instant::now(),
            steps: Mutex::new(Steps::default()),
        })
    }

    /// A context with a new id made of `prefix` and a running number.
    pub fn numbered(prefix: &str) -> Arc<Self> {
        Self::new(format!(
            "{prefix}{}",
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ))
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    fn record(&self, label: String, duration: Duration) {
        let mut steps = self.steps.lock().unwrap_or_else(|e| e.into_inner());
        if steps.kept.len() < MAX_STEPS {
            steps.kept.push((label, duration));
        } else {
            steps.dropped += 1;
        }
    }

    /// The recorded steps, longest first, as one line.
    pub fn steps_summary(&self) -> String {
        let steps = self.steps.lock().unwrap_or_else(|e| e.into_inner());
        if steps.kept.is_empty() {
            return "no steps recorded".to_string();
        }
        let mut kept: Vec<&(String, Duration)> = steps.kept.iter().collect();
        kept.sort_by(|a, b| b.1.cmp(&a.1));
        let mut summary = kept
            .iter()
            .map(|(label, duration)| format!("{label} {} ms", duration.as_millis()))
            .collect::<Vec<_>>()
            .join(", ");
        if steps.dropped > 0 {
            summary.push_str(&format!(" (+{} more steps)", steps.dropped));
        }
        summary
    }
}

tokio::task_local! {
    static TASK: Arc<Context>;
}

thread_local! {
    static THREAD: RefCell<Option<Arc<Context>>> = const { RefCell::new(None) };
}

/// The context of the running code, if it has one.
pub fn current() -> Option<Arc<Context>> {
    TASK.try_with(Arc::clone)
        .ok()
        .or_else(|| THREAD.with(|thread| thread.borrow().clone()))
}

/// The id of the running code's context, if it has one.
pub fn current_id() -> Option<String> {
    current().map(|context| context.id.clone())
}

/// Runs `future` in `context`.
pub async fn scope<F: Future>(context: Arc<Context>, future: F) -> F::Output {
    TASK.scope(context, future).await
}

/// Makes `context` the context of this thread until the guard is dropped.
pub fn enter(context: Option<Arc<Context>>) -> ThreadGuard {
    let previous = THREAD.with(|thread| std::mem::replace(&mut *thread.borrow_mut(), context));
    ThreadGuard { previous }
}

pub struct ThreadGuard {
    previous: Option<Arc<Context>>,
}

impl Drop for ThreadGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        THREAD.with(|thread| *thread.borrow_mut() = previous);
    }
}

/// `tokio::spawn` that keeps the context of the caller.
pub fn spawn<F>(future: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    match current() {
        Some(context) => tokio::spawn(scope(context, future)),
        None => tokio::spawn(future),
    }
}

/// Starts the background work of a job in a new context `prefix<n>`. Logs
/// which context started it and `what` it does, and when it ends, with its
/// steps in the debug mode.
pub fn spawn_job<F>(prefix: &str, what: &str, future: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let context = Context::numbered(prefix);
    log::info!(
        "job {} started by {}: {what}",
        context.id,
        current_id().as_deref().unwrap_or("the server")
    );
    let job = context.clone();
    tokio::spawn(scope(context, async move {
        let output = future.await;
        log::info!("job ended after {} ms", job.elapsed().as_millis());
        if debug() {
            log::debug!("job steps: {}", job.steps_summary());
        }
        output
    }))
}

/// `tokio::task::spawn_blocking` that keeps the context of the caller.
pub fn spawn_blocking<F, R>(f: F) -> tokio::task::JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let context = current();
    tokio::task::spawn_blocking(move || {
        let _context = enter(context);
        f()
    })
}

/// Measures a step of the running work until the returned guard is
/// dropped, then records it (see [`record_step`]).
pub fn step(label: impl Into<String>) -> Step {
    Step {
        label: label.into(),
        started: Instant::now(),
    }
}

pub struct Step {
    label: String,
    started: Instant,
}

impl Drop for Step {
    fn drop(&mut self) {
        let elapsed = self.started.elapsed();
        if debug() {
            log::debug!("{} took {} ms", self.label, elapsed.as_millis());
        }
        record_step(std::mem::take(&mut self.label), elapsed);
    }
}

/// Notes that a step of the running work took `duration`.
pub fn record_step(label: impl Into<String>, duration: Duration) {
    if let Some(context) = current() {
        context.record(label.into(), duration);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn context_follows_tasks_and_blocking_code() {
        let context = Context::new("p7");
        let ids = scope(context.clone(), async {
            let in_task = spawn(async { current_id() }).await.unwrap();
            let in_blocking = spawn_blocking(current_id).await.unwrap();
            record_step("lock source_manager", Duration::from_millis(30));
            record_step("search", Duration::from_millis(900));
            (current_id(), in_task, in_blocking)
        })
        .await;

        assert_eq!(
            ids,
            (
                Some("p7".to_string()),
                Some("p7".to_string()),
                Some("p7".to_string())
            )
        );
        assert_eq!(current_id(), None);
        assert_eq!(
            context.steps_summary(),
            "search 900 ms, lock source_manager 30 ms"
        );
    }

    #[test]
    fn thread_context_is_restored() {
        let outer = enter(Some(Context::new("a")));
        {
            let _inner = enter(Some(Context::new("b")));
            assert_eq!(current_id().as_deref(), Some("b"));
        }
        assert_eq!(current_id().as_deref(), Some("a"));
        drop(outer);
        assert_eq!(current_id(), None);
    }
}
