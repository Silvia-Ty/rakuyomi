//! Cloudflare browser checks: recognizing them in a response and having a
//! real browser (the Android companion app's WebView) solve them, so the
//! request can be sent again with the clearance cookie.
//!
//! Every network path of every source kind uses the same two calls:
//! [`is_challenge`] on the response, then [`solve`] and one retry.
//!
//! A browser window only opens for a user action in one source (see
//! [`with_window`]), one window at a time, and closes again once nobody
//! waits for that action any more. Checks met anywhere else, above all in
//! actions over many sources, fail at once with [`CheckNeeded`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use reqwest::header::HeaderMap;
use tokio_util::sync::CancellationToken;
use url::Url;

/// Cookies and User-Agent of the browser that passed the check. Cloudflare
/// binds the clearance cookie to the User-Agent, so both are used together.
pub struct SolvedChallenge {
    /// `Cookie` header value for the checked URL (`a=b; c=d`).
    pub cookies: String,
    pub user_agent: String,
}

/// Solves the check for a URL in a browser window; set by the Android
/// companion app. The window closes and the call fails once the token is
/// cancelled. Without it (other platforms) checks cannot be solved.
pub type ChallengeSolver = fn(&str, &CancellationToken) -> Result<SolvedChallenge>;

pub static SOLVER: OnceLock<ChallengeSolver> = OnceLock::new();

/// A solve result is reused for this long by the other requests to the
/// same host that hit the check meanwhile, so the browser opens once.
const REUSE_RESULT_FOR: Duration = Duration::from_secs(30);

/// How often a call waiting for the open window looks whether its action
/// was cancelled meanwhile.
const WAIT_STEP: Duration = Duration::from_millis(100);

/// Cloudflare marks its browser check with `cf-mitigated: challenge`.
pub fn is_challenge(headers: &HeaderMap) -> bool {
    headers
        .get("cf-mitigated")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("challenge"))
}

/// A browser check was met where no window may open (an action over many
/// sources, or no user action at all).
#[derive(Debug, thiserror::Error)]
#[error("Cloudflare check needed; its window opens only when the source is used on its own")]
pub struct CheckNeeded;

/// Whether `err` comes from a [`CheckNeeded`]. Some source kinds carry the
/// cause only as text in their own error (WASM sources), so the text is
/// looked at, which every source kind keeps.
pub fn is_check_needed(err: &anyhow::Error) -> bool {
    format!("{err:#}").contains(&CheckNeeded.to_string())
}

tokio::task_local! {
    static WINDOW: Option<CancellationToken>;
}

/// Runs `future`, a user action in one source: browser checks met in its
/// source calls open a window, one at a time. Once `watch` is cancelled
/// (the action was cancelled or nobody waits for it any more) the open
/// window closes and no further one opens.
pub async fn with_window<F: Future>(watch: CancellationToken, future: F) -> F::Output {
    WINDOW.scope(Some(watch), future).await
}

/// Runs `future`, an action over many sources: browser checks met in its
/// source calls fail at once with [`CheckNeeded`] instead of opening
/// windows.
pub async fn without_window<F: Future>(future: F) -> F::Output {
    WINDOW.scope(None, future).await
}

/// How browser checks met in a source call are handled. Source calls run
/// on blocking threads and source workers, outside the async task that
/// [`with_window`] marks, so the context is taken along explicitly:
/// [`CheckContext::of_task`] where the call leaves the task,
/// [`CheckContext::of_thread`] where a call is handed to a worker thread,
/// and [`CheckContext::enter`] on the thread that runs it.
#[derive(Clone, Default)]
pub struct CheckContext {
    /// Set for a user action in one source: a window may open until the
    /// token is cancelled.
    window: Option<CancellationToken>,
}

thread_local! {
    static CURRENT: RefCell<CheckContext> = const { RefCell::new(CheckContext { window: None }) };
}

impl CheckContext {
    /// The context of the async task running now (no window outside
    /// [`with_window`]).
    pub fn of_task() -> Self {
        CheckContext {
            window: WINDOW.try_with(Clone::clone).ok().flatten(),
        }
    }

    /// The context of the source call running on this thread.
    pub fn of_thread() -> Self {
        CURRENT.with(|current| current.borrow().clone())
    }

    /// Makes this the context of the source call running on this thread
    /// until the returned guard is dropped.
    pub fn enter(self) -> EnteredContext {
        EnteredContext(Some(CURRENT.with(|current| current.replace(self))))
    }
}

/// Puts the previous context of the thread back when dropped.
pub struct EnteredContext(Option<CheckContext>);

impl Drop for EnteredContext {
    fn drop(&mut self) {
        if let Some(previous) = self.0.take() {
            CURRENT.with(|current| *current.borrow_mut() = previous);
        }
    }
}

/// Recent solve results by host, see [`REUSE_RESULT_FOR`].
fn recent_results() -> MutexGuard<'static, HashMap<String, (Instant, Result<(), String>)>> {
    static RESULTS: OnceLock<Mutex<HashMap<String, (Instant, Result<(), String>)>>> =
        OnceLock::new();
    RESULTS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Waits until no other browser window is open; the guard keeps the
/// window slot until the check is done. Fails once `watch` is cancelled.
fn wait_for_window(watch: &CancellationToken) -> Result<MutexGuard<'static, ()>> {
    static WINDOW_SLOT: Mutex<()> = Mutex::new(());
    loop {
        if watch.is_cancelled() {
            anyhow::bail!("the action was cancelled before the Cloudflare check was passed");
        }
        match WINDOW_SLOT.try_lock() {
            Ok(slot) => return Ok(slot),
            Err(TryLockError::Poisoned(e)) => return Ok(e.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(WAIT_STEP),
        }
    }
}

/// Has the browser check for `url` solved and stores the clearance cookie
/// and User-Agent in the shared cookie store, where every source kind takes
/// them from. Blocks until the browser is done (the user may have to
/// click). Opens a window only in a user action in one source (see
/// [`with_window`]) and fails with [`CheckNeeded`] elsewhere. Only one
/// window is open at a time; requests that hit the check of the same host
/// meanwhile take its result.
pub fn solve(url: &Url) -> Result<()> {
    let host = url
        .host_str()
        .context("the URL of the Cloudflare check has no host")?;
    let Some(watch) = CheckContext::of_thread().window else {
        return Err(CheckNeeded.into());
    };
    let _window_slot = wait_for_window(&watch)?;
    if let Some((at, result)) = recent_results().get(host) {
        if at.elapsed() < REUSE_RESULT_FOR {
            return result.clone().map_err(|e| anyhow!(e));
        }
    }

    let result = run_solver(url, host, &watch).map_err(|e| format!("{e:#}"));
    // A window closed because the action was cancelled says nothing about
    // the check; the next action opens it again.
    if !watch.is_cancelled() {
        recent_results().insert(host.to_string(), (Instant::now(), result.clone()));
    }
    result.map_err(|e| anyhow!(e))
}

/// Wall-clock time during which at least one browser check was open:
/// (time of the finished stretches, open checks, start of the open stretch).
static SOLVING: Mutex<(Duration, usize, Option<Instant>)> = Mutex::new((Duration::ZERO, 0, None));

/// Total time browser checks have been open so far, including the one
/// open right now. Time limits of source calls leave it out, as the user
/// may be clicking meanwhile.
fn time_spent_solving() -> Duration {
    let state = SOLVING.lock().unwrap_or_else(|e| e.into_inner());
    state.0 + state.2.map(|since| since.elapsed()).unwrap_or_default()
}

struct SolvingGuard;

impl SolvingGuard {
    fn start() -> Self {
        let mut state = SOLVING.lock().unwrap_or_else(|e| e.into_inner());
        if state.1 == 0 {
            state.2 = Some(Instant::now());
        }
        state.1 += 1;
        SolvingGuard
    }
}

impl Drop for SolvingGuard {
    fn drop(&mut self) {
        let mut state = SOLVING.lock().unwrap_or_else(|e| e.into_inner());
        state.1 -= 1;
        if state.1 == 0 {
            if let Some(since) = state.2.take() {
                state.0 += since.elapsed();
            }
        }
    }
}

/// A time limit for a source call that does not run while a browser
/// check is open.
#[derive(Clone, Copy)]
pub struct Deadline {
    at: Instant,
    spent_at_start: Duration,
}

impl Deadline {
    /// The limit `limit` from now.
    pub fn after(limit: Duration) -> Self {
        Deadline {
            at: Instant::now() + limit,
            spent_at_start: time_spent_solving(),
        }
    }

    /// Time left until the limit; zero once it has passed.
    pub fn remaining(&self) -> Duration {
        let at = self.at + time_spent_solving().saturating_sub(self.spent_at_start);
        at.saturating_duration_since(Instant::now())
    }

    pub fn has_passed(&self) -> bool {
        self.remaining().is_zero()
    }
}

/// Like [`Receiver::recv_timeout`], with the time of browser checks left
/// out of `limit`.
pub fn recv_timeout<T>(rx: &Receiver<T>, limit: Duration) -> Result<T, RecvTimeoutError> {
    let deadline = Deadline::after(limit);
    loop {
        match rx.recv_timeout(deadline.remaining()) {
            Err(RecvTimeoutError::Timeout) if !deadline.has_passed() => continue,
            other => return other,
        }
    }
}

/// A response whose browser check [`pass_check`] can look at.
pub trait CheckedResponse {
    fn headers(&self) -> &HeaderMap;
    fn url(&self) -> &Url;
}

impl CheckedResponse for reqwest::Response {
    fn headers(&self) -> &HeaderMap {
        self.headers()
    }
    fn url(&self) -> &Url {
        self.url()
    }
}

impl CheckedResponse for reqwest::blocking::Response {
    fn headers(&self) -> &HeaderMap {
        self.headers()
    }
    fn url(&self) -> &Url {
        self.url()
    }
}

/// When `response` is a Cloudflare browser check, has it solved and sends
/// the request once more with `resend` (which sets the stored headers of
/// the host, see [`crate::cookie_store::apply_host_headers`]). Fails with
/// the reason when the check cannot be passed.
pub fn pass_check<R: CheckedResponse>(
    response: R,
    resend: impl FnOnce() -> Result<R>,
) -> Result<R> {
    if !is_challenge(response.headers()) {
        return Ok(response);
    }
    let url = response.url().clone();
    solve(&url).with_context(|| format!("{url} answered with a Cloudflare browser check"))?;
    let response = resend()?;
    if is_challenge(response.headers()) {
        anyhow::bail!("{url} still answered with a Cloudflare browser check after it was passed");
    }
    Ok(response)
}

/// A source call ran out of time (browser check time not counted).
#[derive(Debug, thiserror::Error)]
#[error("timed out")]
pub struct TimedOut;

/// Like [`tokio::time::timeout`], with the time of browser checks left
/// out of `limit`.
pub async fn timeout<F: std::future::Future>(
    limit: Duration,
    future: F,
) -> Result<F::Output, TimedOut> {
    let deadline = Deadline::after(limit);
    tokio::pin!(future);
    loop {
        match tokio::time::timeout(deadline.remaining(), &mut future).await {
            Ok(output) => return Ok(output),
            Err(_) if !deadline.has_passed() => continue,
            Err(_) => return Err(TimedOut),
        }
    }
}

fn run_solver(url: &Url, host: &str, watch: &CancellationToken) -> Result<()> {
    let solver = SOLVER
        .get()
        .context("no browser is available to pass the Cloudflare check")?;
    log::info!("solving the Cloudflare check for {url}");
    let solved = {
        let _solving = SolvingGuard::start();
        solver(url.as_str(), watch).context("the Cloudflare check was not passed")?
    };

    let set_cookies: Vec<String> = solved
        .cookies
        .split(';')
        .map(str::trim)
        .filter(|pair| pair.contains('='))
        .map(|pair| format!("{pair}; Path=/"))
        .collect();
    crate::cookie_store::record_set_cookie_headers(url, &set_cookies);
    crate::cookie_store::set_user_agent_for_host(host, &solved.user_agent);
    log::info!("Cloudflare check for {host} passed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked_url() -> Url {
        Url::parse("https://example.com/manga").unwrap()
    }

    #[test]
    fn no_window_outside_a_user_action() {
        let err = solve(&checked_url()).unwrap_err();
        assert!(err.is::<CheckNeeded>());
        assert!(is_check_needed(&err.context("search failed")));
        assert!(is_check_needed(&anyhow!("source failed: {}", CheckNeeded)));
        assert!(!is_check_needed(&anyhow!("source failed")));
    }

    #[tokio::test]
    async fn window_only_inside_with_window() {
        assert!(CheckContext::of_task().window.is_none());
        let watch = CancellationToken::new();
        let inside = with_window(watch, async { CheckContext::of_task().window.is_some() }).await;
        assert!(inside);
        let bulk = with_window(
            CancellationToken::new(),
            without_window(async { CheckContext::of_task().window.is_some() }),
        )
        .await;
        assert!(!bulk);
    }

    #[test]
    fn entered_context_is_put_back() {
        let watch = CancellationToken::new();
        {
            let _entered = CheckContext {
                window: Some(watch),
            }
            .enter();
            assert!(CheckContext::of_thread().window.is_some());
        }
        assert!(CheckContext::of_thread().window.is_none());
    }

    #[test]
    fn cancelled_action_opens_no_window() {
        let watch = CancellationToken::new();
        watch.cancel();
        let _entered = CheckContext {
            window: Some(watch),
        }
        .enter();
        let err = solve(&checked_url()).unwrap_err();
        assert!(!err.is::<CheckNeeded>());
        assert!(format!("{err:#}").contains("cancelled"));
    }
}
