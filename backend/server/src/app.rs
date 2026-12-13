use shared::log_err::LogErr;
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
#[cfg(not(feature = "ffi"))]
use std::sync::mpsc;
use std::sync::Arc;

use anyhow::{Context, Result};
use log::{debug, error, info, warn, LevelFilter, Log, Metadata, Record};
use serde::Serialize;
use tokio::sync::{Mutex, Semaphore};

use axum::extract::Request;
use axum::extract::State as StateExtractor;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::{routing::get, Json, Router};
use shared::chapter_storage::ChapterStorage;
use shared::database::Database;
use shared::settings::Settings;
use shared::source_manager::SourceManager;
use shared::usecases::install_update::cleanup_update_backup;

use crate::build_info::{get_build_info, DEFAULT_SETTINGS_JSON};
use crate::listener::{pick_listener, ResolvedListener};
use crate::state::{SourcesLoading, SourcesLoadingState, State};
use crate::{job, manga, playlists, settings, source, system, update};

/// Initialize logging. Safe to call multiple times; only the first invocation
/// installs the logger.
///
/// - **Linux e-readers** (`not(ffi)`): Bounded `sync_channel(200)` with a
///   background thread. `try_send()` drops messages when full — zero blocking,
///   zero OOM risk on low-RAM devices.
/// - **Android** (`ffi`): Direct stderr writes — JNI captures stderr natively,
///   no channel or background thread needed.
pub fn init_logging() {
    if std::env::var("RUST_LOG").is_err() {
        std::env::set_var("RUST_LOG", "info");
    }

    let max_level = parse_log_level(&std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()));
    crate::file_log::set_base_level(max_level);

    #[cfg(not(feature = "ffi"))]
    {
        let (sender, receiver) = mpsc::sync_channel::<String>(200);

        std::thread::Builder::new()
            .name("rakuyomi-log".into())
            .spawn(move || {
                let mut stderr = std::io::stderr();
                while let Ok(msg) = receiver.recv() {
                    let _ = stderr.write_all(msg.as_bytes());
                }
            })
            .expect("failed to spawn logging thread");

        let _ = log::set_boxed_logger(Box::new(ChannelLogger { sender }));
    }

    #[cfg(feature = "ffi")]
    {
        let _ = log::set_boxed_logger(Box::new(StderrLogger));
    }

    log::set_max_level(max_level);

    // With `panic = "unwind"` a panic only ends the task or thread it
    // happened in. Write it to the log, where it would otherwise be lost.
    std::panic::set_hook(Box::new(|info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let thread = std::thread::current();
        log::error!(
            "panic in thread {} at {location}: {message}",
            thread.name().unwrap_or("?")
        );
    }));
}

fn parse_log_level(rust_log: &str) -> LevelFilter {
    // Parse all comma-separated directives like "info,server=debug,shared=trace"
    // and return the most verbose (highest) level found.
    let mut max_level = LevelFilter::Info;
    for directive in rust_log.split(',') {
        // Strip target prefix: "server=debug" → "debug"
        let level_str = directive
            .trim()
            .rsplit_once('=')
            .map(|(_, level)| level)
            .unwrap_or(directive.trim());
        let level = match level_str.to_lowercase().as_str() {
            "error" => LevelFilter::Error,
            "warn" | "warning" => LevelFilter::Warn,
            "info" => LevelFilter::Info,
            "debug" => LevelFilter::Debug,
            "trace" => LevelFilter::Trace,
            _ => continue,
        };
        if level > max_level {
            max_level = level;
        }
    }
    max_level
}

/// A `log::Log` implementation that sends formatted messages through a bounded
/// channel. When the channel is full, messages are silently dropped.
#[cfg(not(feature = "ffi"))]
struct ChannelLogger {
    sender: mpsc::SyncSender<String>,
}

#[cfg(not(feature = "ffi"))]
impl Log for ChannelLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }

        // Errors (and, if asked for, everything) go to the log files; stderr only
        // gets what RUST_LOG asks for.
        crate::file_log::write(record);
        if record.level() > crate::file_log::base_level() {
            return;
        }

        // Compact format: [LEVEL target] message
        // No timestamps — the Lua log capturer adds its own context.
        let msg = format!("[{}] {}\n", record.level(), record.args(),);

        // Silently drop if the channel is full (bounded at 200).
        let _ = self.sender.try_send(msg);
    }

    fn flush(&self) {}
}

/// Android-only: writes directly to stderr. JNI captures stderr natively,
/// so no channel or background thread is needed.
#[cfg(feature = "ffi")]
struct StderrLogger;

#[cfg(feature = "ffi")]
impl Log for StderrLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }

        // Errors (and, if asked for, everything) go to the log files; stderr only
        // gets what RUST_LOG asks for.
        crate::file_log::write(record);
        if record.level() > crate::file_log::base_level() {
            return;
        }
        let mut stderr = std::io::stderr();
        let _ = writeln!(stderr, "[{}] {}", record.level(), record.args());
    }

    fn flush(&self) {}
}

/// Build the full axum router with the given state. Exposed so both the
/// binary entry point and the JNI bridge can share it.
pub fn build_router(state: State) -> Router {
    let router = Router::new()
        .route("/health-check", get(health_check))
        .merge(manga::routes())
        .merge(playlists::routes())
        .merge(job::routes())
        .merge(settings::routes())
        .merge(source::routes())
        .merge(update::routes())
        .merge(system::routes());
    router
        .layer(middleware::from_fn(browser_check_window))
        .layer(middleware::from_fn(request_logger))
        .with_state(state)
}

/// A request taking longer than this is logged with its steps.
const SLOW_REQUEST: std::time::Duration = std::time::Duration::from_secs(1);

/// Runs every request of the plugin in its own log context and logs it with
/// its status and duration. The context has the number the plugin gave the
/// request (header `X-Rakuyomi-Request`), so the plugin's and the server's
/// lines of one request carry the same id. A slow request is logged as a
/// warning with the steps it took (waiting for locks, calls into sources,
/// network requests).
async fn request_logger(req: Request, next: Next) -> Response {
    let method = req.method().to_string();
    let path = req.uri().path().to_string();
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| path.clone());
    let context = req
        .headers()
        .get("x-rakuyomi-request")
        .and_then(|value| value.to_str().ok())
        .filter(|id| !id.is_empty() && id.len() <= 16)
        .map(shared::log_context::Context::new)
        .unwrap_or_else(|| shared::log_context::Context::numbered("r"));
    // The plugin's log lines are no work of their own.
    let quiet = path == "/system/plugin-log";

    let response = shared::log_context::scope(context.clone(), async {
        if !quiet {
            debug!("request {method} {path_and_query} started");
        }
        next.run(req).await
    })
    .await;

    let elapsed = context.elapsed();
    let duration = elapsed.as_millis();
    let status = response.status().as_u16();
    shared::log_context::scope(context.clone(), async {
        if elapsed >= SLOW_REQUEST {
            warn!(
                "request {method} {path_and_query} -> {status} took {duration} ms: {}",
                context.steps_summary()
            );
        } else if !quiet {
            info!("request {method} {path_and_query} -> {status} in {duration} ms");
            if shared::log_context::debug() {
                debug!("steps: {}", context.steps_summary());
            }
        }
    })
    .await;

    #[cfg(all(target_os = "android", feature = "ffi"))]
    {
        // Format as CSV-like string for Kotlin to parse easily
        // method|path|status|duration
        let log_entry = format!("{}|{}|{}|{}", method, path, status, duration);
        crate::jni::push_log(log_entry);
    }

    response
}

/// Every request of the plugin is a user action KOReader waits for: a
/// Cloudflare check met in it may open a browser window (one at a time,
/// see `shared::cloudflare`). The window closes when the request ends or
/// KOReader drops it, e.g. because KOReader was closed. Actions over many
/// sources mark themselves with `shared::cloudflare::without_window`.
async fn browser_check_window(req: Request, next: Next) -> Response {
    let watch = tokio_util::sync::CancellationToken::new();
    let _closes_window = watch.clone().drop_guard();
    shared::cloudflare::with_window(watch, next.run(req)).await
}

#[derive(Serialize)]
struct HealthCheck {
    /// Whether the installed sources are still loading, see [`build_state`].
    sources: SourcesLoadingState,
    /// Whether the debug mode is on: the plugin then also sends its info
    /// and debug lines.
    debug_logging: bool,
}

/// Answers at once, also while the sources load: it does not need the
/// source manager.
async fn health_check(
    StateExtractor(State {
        sources_loading, ..
    }): StateExtractor<State>,
) -> Json<HealthCheck> {
    Json(HealthCheck {
        sources: sources_loading.get(),
        debug_logging: shared::log_context::debug(),
    })
}

/// Construct the [`State`] from a home path. This performs all the
/// filesystem bootstrapping (creating directories, writing default
/// settings, opening the database) and starts loading the sources in the
/// background.
pub async fn build_state(home_path: PathBuf) -> Result<State> {
    fs::create_dir_all(&home_path)
        .context("while trying to ensure rakuyomi's home folder exists")?;

    crate::file_log::set_directory(home_path.join("logs"));

    let sources_path = home_path.join("sources");
    let database_path = home_path.join("database.db");
    let default_downloads_folder_path = home_path.join("downloads");
    let settings_path = home_path.join("settings.json");

    let database = Database::new(&database_path)
        .await
        .context("couldn't open database file")?;
    if !settings_path.exists() {
        info!(
            "settings file not found at {}, creating default",
            settings_path.display()
        );
        fs::write(&settings_path, DEFAULT_SETTINGS_JSON).with_context(|| {
            format!(
                "couldn't write default settings file at {}",
                settings_path.display()
            )
        })?;
    }
    let cookies_path = home_path.join("cookies.json");
    shared::cookie_store::init_cookie_store_with_path(&cookies_path)
        .context("couldn't initialize cookie store")?;
    let settings = Settings::from_file(&settings_path)
        .with_context(|| format!("couldn't read settings file at {}", settings_path.display()))?;

    crate::file_log::set_level(settings.log_level);
    shared::tls::set_proxy_url(settings.proxy_url.clone());

    let source_manager = SourceManager::from_folder(sources_path, settings.clone())
        .context("couldn't create source manager")?;

    let downloads_folder_path = settings
        .storage_path
        .clone()
        .unwrap_or(default_downloads_folder_path);

    let startup_log = crate::state::StartupLog::new();

    let mut chapter_storage = ChapterStorage::new(
        downloads_folder_path,
        settings.storage_size_limit.0,
        settings.ram_storage_enabled,
    )
    .context("couldn't initialize chapter storage")?;

    if settings.ram_storage_enabled {
        // Clean up old files on startup
        chapter_storage
            .clean_tmpfs()
            .await
            .log_err("cleaning tmpfs");
        if let Err(e) = chapter_storage.enable_ram(settings.ram_storage_size_mb) {
            let hint = crate::error::setcap_hint();
            let msg = format!("RAM storage unavailable at startup: {e:#}{hint}");
            warn!("{msg}");
            startup_log.push(msg).await;
        }
    }

    if settings.enabled_cron_check_mangas_update {
        let db_clone = database.clone();
        let sm_clone = source_manager.clone();
        let cs_clone = chapter_storage.clone();
        let settings = settings.clone();

        shared::log_context::spawn(async move {
            shared::usecases::run_manga_cron(&db_clone, &cs_clone, &sm_clone, &settings).await;
        });
    }

    let job_state = job::State::default();
    job::spawn_watchdog(&job_state);

    let state = State {
        source_manager: Arc::new(shared::tracked_mutex::TrackedMutex::new(
            "source_manager",
            source_manager,
        )),
        database: Arc::new(database),
        chapter_storage: Arc::new(shared::tracked_mutex::TrackedMutex::new(
            "chapter_storage",
            chapter_storage,
        )),
        settings: Arc::new(shared::tracked_mutex::TrackedMutex::new(
            "settings", settings,
        )),
        settings_path,
        job_state,
        cancel_token_store: Arc::new(Mutex::new(HashMap::new())),
        download_semaphore: Arc::new(Semaphore::new(3)),
        startup_log,
        sources_loading: SourcesLoading::new(),
    };

    spawn_source_loading(&state).await;

    Ok(state)
}

/// Loads all installed sources in the background. With thousands of sources
/// this takes a while (about 40 s with over 4000), and the server must answer
/// meanwhile: the plugin waiting for it froze KOReader. The source manager
/// is locked before this returns and stays locked until loading is done, so
/// requests that need sources wait for it; `/health-check` reports the
/// progress. A failure leaves the server running without sources.
async fn spawn_source_loading(state: &State) {
    let mut source_manager = state.source_manager.lock_owned().await;
    let manager = state.source_manager.clone();
    let sources_loading = state.sources_loading.clone();
    let startup_log = state.startup_log.clone();
    let settings = state.settings.clone();
    let loaded_manager = manager.clone();

    shared::log_context::spawn(async move {
        // Loading is blocking work; keep it off the threads that answer requests.
        let loaded = shared::log_context::spawn_blocking(move || -> Result<()> {
            source_manager.sources_by_id = source_manager
                .load_all_sources(&manager)
                .context("couldn't load sources")?;
            // A failure here must not stop the backend from starting.
            if let Err(error) = source_manager.discard_stale_preview() {
                warn!("couldn't remove the source of an old preview: {error:#}");
            }
            Ok(())
        })
        .await
        .unwrap_or_else(|error| Err(anyhow::anyhow!("loading the sources stopped: {error}")));

        match loaded {
            Ok(()) => {
                info!("all sources loaded");
                sources_loading.set(SourcesLoadingState::Ready);

                let source_lists = settings.lock().await.source_lists.clone();
                match shared::usecases::fill_source_languages(source_lists, loaded_manager).await {
                    Ok(0) => {}
                    Ok(count) => info!("added the language of {count} sources"),
                    Err(error) => warn!("couldn't add source languages: {error:#}"),
                }
            }
            Err(error) => {
                error!("{error:#}");
                startup_log.push(format!("{error:#}")).await;
                sources_loading.set(SourcesLoadingState::Failed);
            }
        }
    });
}

/// Run the server on a transport chosen by [`pick_listener`].
///
/// This is the main entry point used by the standalone binary. Blocks
/// until the listener is closed or an error occurs.
pub async fn run(home_path: PathBuf) -> Result<()> {
    cleanup_update_backup();
    let listener = pick_listener().await?;
    let state = build_state(home_path).await?;
    let version = get_build_info()
        .map(|info| info.format_display())
        .unwrap_or_else(|| "unknown".into());
    info!("starting rakuyomi {} on {}", version, listener.describe());
    serve(listener, state, None).await
}

/// Serve the router on the given listener, optionally listening for a
/// shutdown signal. Returns when the server stops (either due to an
/// error or the shutdown signal firing).
pub async fn serve(
    listener: ResolvedListener,
    state: State,
    shutdown: Option<tokio::sync::oneshot::Receiver<()>>,
) -> Result<()> {
    let app = build_router(state);
    let shutdown_fut = shutdown.map(|rx| async move {
        let _ = rx.await;
    });
    match (listener, shutdown_fut) {
        (ResolvedListener::Tcp(l), Some(s)) => {
            axum::serve(l, app).with_graceful_shutdown(s).await?
        }
        (ResolvedListener::Tcp(l), None) => axum::serve(l, app).await?,
        (ResolvedListener::Unix(l, _), Some(s)) => {
            axum::serve(l, app).with_graceful_shutdown(s).await?
        }
        (ResolvedListener::Unix(l, _), None) => axum::serve(l, app).await?,
    }
    Ok(())
}

/// Print the build info line if available.
pub fn log_startup() {
    init_logging();
    info!(
        "starting rakuyomi, version: {}",
        get_build_info()
            .map(|info| info.format_display())
            .unwrap_or_else(|| "unknown".into())
    );
}
