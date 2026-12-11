//! JNI entry points for the Android companion app.
//!
//! The companion app (`git.shin.rakuyomi_bridge`) loads this crate as a
//! shared object via `System.loadLibrary("rakuyomi_server")` and calls:
//!
//! * `RakuyomiServer.nativeStart(homePath, port)` to spin up the HTTP
//!   server in a background tokio runtime.
//! * `RakuyomiServer.nativeStop()` to gracefully stop the server and
//!   tear down the runtime.
//! * `RakuyomiServer.nativeIsRunning()` to check whether a server is
//!   currently alive in this process.

use std::path::PathBuf;
use std::sync::{Mutex as StdMutex, OnceLock};
use std::time::Duration;

use jni::errors::LogErrorAndDefault;
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jint, jlong, jstring};
use jni::EnvUnowned;

use log::error;
use serde::{Deserialize, Serialize};
use tokio::sync::{oneshot, Mutex as AsyncMutex};
use tokio::task::JoinHandle;

use crate::listener::pick_listener;

/// How long to wait for the server to drain before forcefully shutting down.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// Helper for graceful shutdown: a oneshot channel where the sender
/// triggers the server to stop.
type ShutdownSignal = oneshot::Sender<()>;
type ShutdownReceiver = oneshot::Receiver<()>;

fn shutdown_pair() -> (ShutdownSignal, ShutdownReceiver) {
    oneshot::channel()
}

#[cfg(feature = "api_18")]
mod android_polyfills {
    use std::os::raw::{c_int, c_void};

    #[no_mangle]
    pub unsafe extern "C" fn epoll_create1(flags: c_int) -> c_int {
        let fd = libc::syscall(libc::SYS_epoll_create, 1) as c_int;
        if fd >= 0 && (flags & libc::O_CLOEXEC) != 0 {
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        fd
    }

    #[no_mangle]
    pub unsafe extern "C" fn dl_iterate_phdr(
        _callback: Option<unsafe extern "C" fn(*mut c_void, usize, *mut c_void) -> c_int>,
        _data: *mut c_void,
    ) -> c_int {
        0
    }

    #[no_mangle]
    pub unsafe extern "C" fn signal(_signum: c_int, _handler: usize) -> usize {
        0
    }
}

#[derive(Serialize, Deserialize)]
pub struct PendingRequest {
    pub id: u64,
    pub url: String,
    pub method: String,
    pub headers: std::collections::HashMap<String, String>,
    #[serde(with = "serde_bytes")]
    pub body: Option<Vec<u8>>,
}

pub struct NetworkResponse {
    pub status_code: u16,
    pub headers: std::collections::HashMap<String, String>,
    pub body: Option<Vec<u8>>,
}

type ResponseTx = oneshot::Sender<Result<NetworkResponse, String>>;

static JAVA_VM: OnceLock<jni::JavaVM> = OnceLock::new();
static SERVER_CLASS: OnceLock<jni::objects::Global<JClass<'static>>> = OnceLock::new();
static NET_PENDING: OnceLock<StdMutex<std::collections::HashMap<u64, ResponseTx>>> =
    OnceLock::new();
static REQ_ID_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn net_pending() -> &'static StdMutex<std::collections::HashMap<u64, ResponseTx>> {
    NET_PENDING.get_or_init(|| StdMutex::new(std::collections::HashMap::new()))
}

pub async fn bridge_net_send(
    req: &shared::source::wasm_store::RequestBuildingState,
) -> anyhow::Result<shared::source::wasm_store::ResponseData> {
    let id = REQ_ID_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let (tx, rx) = oneshot::channel();

    let pending = PendingRequest {
        id,
        url: req.url.as_ref().map(|u| u.to_string()).unwrap_or_default(),
        method: req
            .method
            .as_ref()
            .map(|m| m.to_string())
            .unwrap_or_else(|| "GET".to_string()),
        headers: with_stored_user_agent(req),
        body: req.body.clone(),
    };

    // The Bridge app sends the request; it adds the cookies of its WebView.
    let method =
        reqwest::Method::from_bytes(pending.method.as_bytes()).unwrap_or(reqwest::Method::GET);
    let sent = req.url.as_ref().map(|url| {
        shared::net_log::Sent::new(
            &method,
            url,
            pending
                .headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_bytes())),
        )
    });

    let json = serde_json::to_string(&pending).unwrap_or_default();

    if let Ok(mut pending_map) = net_pending().lock() {
        pending_map.insert(id, tx);
    }

    // Proactively call Kotlin
    if let Some(vm) = JAVA_VM.get() {
        vm.attach_current_thread(|env| {
            if let Some(class) = SERVER_CLASS.get() {
                if let Ok(jstr) = env.new_string(&json) {
                    let res = env.call_static_method(
                        class,
                        jni::jni_str!("onNetworkRequest"),
                        jni::jni_sig!("(JLjava/lang/String;)V"),
                        &[
                            jni::objects::JValue::Long(id as jlong),
                            jni::objects::JValue::Object(&jstr.into()),
                        ],
                    );
                    if let Err(e) = res {
                        error!("failed to call onNetworkRequest: {e}");
                    }
                } else {
                    error!("failed to create JString for request {id}");
                }
            } else {
                error!("SERVER_CLASS not initialized, cannot call Kotlin");
            }
            Ok::<(), jni::errors::Error>(())
        })?;
    } else {
        error!("JAVA_VM not initialized, cannot call Kotlin");
    }

    let res = match rx
        .await
        .map_err(|_| anyhow::anyhow!("Bridge dropped"))
        .and_then(|res| res.map_err(anyhow::Error::msg))
    {
        Ok(res) => res,
        Err(error) => {
            if let Some(sent) = &sent {
                sent.failed(&format!("{error:#}"));
            }
            return Err(error);
        }
    };

    let mut header_map = reqwest::header::HeaderMap::new();
    for (k, v) in res.headers {
        if let (Ok(name), Ok(val)) = (
            reqwest::header::HeaderName::from_bytes(k.as_bytes()),
            reqwest::header::HeaderValue::from_str(&v),
        ) {
            header_map.insert(name, val);
        }
    }

    let status_code = reqwest::StatusCode::from_u16(res.status_code)?;
    if let Some(sent) = &sent {
        let body = if sent.wants_body(status_code, &header_map) {
            res.body.as_deref()
        } else {
            None
        };
        sent.answered(status_code, &header_map, body);
    }

    Ok(shared::source::wasm_store::ResponseData {
        url: reqwest::Url::parse(&pending.url)?,
        status_code,
        headers: header_map,
        body: res.body,
        bytes_read: 0,
    })
}

/// The request headers, with the User-Agent stored for the host in place
/// of the one the source set (e.g. the one of the browser that passed a
/// Cloudflare check, as the clearance cookie only counts with it). The
/// cookies come from the WebView cookie store the Bridge shares.
fn with_stored_user_agent(
    req: &shared::source::wasm_store::RequestBuildingState,
) -> std::collections::HashMap<String, String> {
    let mut headers = req.headers.clone();
    let host = req.url.as_ref().and_then(|url| url.host_str());
    if let Some((Some(user_agent), _)) =
        host.map(shared::cookie_store::get_user_agent_and_cookie_header)
    {
        headers.retain(|name, _| !name.eq_ignore_ascii_case("user-agent"));
        headers.insert("User-Agent".to_string(), user_agent);
    }
    headers
}

type ChallengeTx = std::sync::mpsc::Sender<Result<shared::cloudflare::SolvedChallenge, String>>;

static CHALLENGE_PENDING: OnceLock<StdMutex<std::collections::HashMap<u64, ChallengeTx>>> =
    OnceLock::new();

/// Longest wait for the Bridge window of a Cloudflare check. The window
/// closes itself earlier; this only ends the wait if the Bridge never
/// answers.
const CHALLENGE_WAIT: Duration = Duration::from_secs(5 * 60);

/// How often a wait for the Bridge window looks whether its action was
/// cancelled meanwhile.
const CHALLENGE_CANCEL_CHECK: Duration = Duration::from_millis(200);

fn challenge_pending() -> &'static StdMutex<std::collections::HashMap<u64, ChallengeTx>> {
    CHALLENGE_PENDING.get_or_init(|| StdMutex::new(std::collections::HashMap::new()))
}

/// Has the Bridge open the URL in a visible browser window so the
/// Cloudflare check passes, and returns the browser's cookies and
/// User-Agent. Blocks until the window is closed; closes it once `watch`
/// is cancelled.
fn bridge_solve_challenge(
    url: &str,
    watch: &tokio_util::sync::CancellationToken,
) -> anyhow::Result<shared::cloudflare::SolvedChallenge> {
    let id = REQ_ID_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let (tx, rx) = std::sync::mpsc::channel();
    challenge_pending()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, tx);

    let result = call_on_solve_challenge(id, url).and_then(|()| wait_for_challenge(id, &rx, watch));
    challenge_pending()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id);
    result?.map_err(anyhow::Error::msg)
}

/// Waits for the answer of the Bridge window `id`.
fn wait_for_challenge(
    id: u64,
    rx: &std::sync::mpsc::Receiver<Result<shared::cloudflare::SolvedChallenge, String>>,
    watch: &tokio_util::sync::CancellationToken,
) -> anyhow::Result<Result<shared::cloudflare::SolvedChallenge, String>> {
    let deadline = std::time::Instant::now() + CHALLENGE_WAIT;
    loop {
        match rx.recv_timeout(CHALLENGE_CANCEL_CHECK) {
            Ok(answer) => return Ok(answer),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                anyhow::bail!("the answer of the Bridge got lost")
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if watch.is_cancelled() {
                    if let Err(err) = call_on_close_challenge(id) {
                        log::warn!("{err:#}");
                    }
                    anyhow::bail!("the action was cancelled; the Cloudflare window was closed");
                }
                if std::time::Instant::now() >= deadline {
                    anyhow::bail!(
                        "the Bridge did not answer within {} minutes",
                        CHALLENGE_WAIT.as_secs() / 60
                    );
                }
            }
        }
    }
}

fn call_on_solve_challenge(id: u64, url: &str) -> anyhow::Result<()> {
    let vm = JAVA_VM
        .get()
        .ok_or_else(|| anyhow::anyhow!("the Bridge is not connected"))?;
    let class = SERVER_CLASS
        .get()
        .ok_or_else(|| anyhow::anyhow!("the Bridge is not connected"))?;
    vm.attach_current_thread(|env| {
        let jstr = env.new_string(url)?;
        env.call_static_method(
            class,
            jni::jni_str!("onSolveChallenge"),
            jni::jni_sig!("(JLjava/lang/String;)V"),
            &[
                jni::objects::JValue::Long(id as jlong),
                jni::objects::JValue::Object(&jstr.into()),
            ],
        )?;
        Ok::<(), jni::errors::Error>(())
    })
    .map_err(|e| anyhow::anyhow!("failed to ask the Bridge to open the browser: {e}"))
}

/// Has the Bridge close the window `id` without an answer.
fn call_on_close_challenge(id: u64) -> anyhow::Result<()> {
    let vm = JAVA_VM
        .get()
        .ok_or_else(|| anyhow::anyhow!("the Bridge is not connected"))?;
    let class = SERVER_CLASS
        .get()
        .ok_or_else(|| anyhow::anyhow!("the Bridge is not connected"))?;
    vm.attach_current_thread(|env| {
        env.call_static_method(
            class,
            jni::jni_str!("onCloseChallenge"),
            jni::jni_sig!("(J)V"),
            &[jni::objects::JValue::Long(id as jlong)],
        )?;
        Ok::<(), jni::errors::Error>(())
    })
    .map_err(|e| anyhow::anyhow!("failed to ask the Bridge to close the browser: {e}"))
}

static LOG_QUEUE: OnceLock<StdMutex<Vec<String>>> = OnceLock::new();

fn log_queue() -> &'static StdMutex<Vec<String>> {
    LOG_QUEUE.get_or_init(|| StdMutex::new(Vec::new()))
}

pub fn push_log(log: String) {
    if let Ok(mut queue) = log_queue().lock() {
        queue.push(log);
        // Keep only last 1000 logs for safety
        if queue.len() > 1000 {
            queue.remove(0);
        }
    }
}

/// Status codes returned by the JNI entry points.
pub mod status {
    use jni::sys::jint;
    pub const OK: jint = 0;
    pub const ALREADY_RUNNING: jint = 1;
    pub const INVALID_ARGUMENT: jint = 2;
    pub const RUNTIME_INIT_FAILED: jint = 3;
    pub const RUNTIME_TASK_FAILED: jint = 4;
    pub const NOT_RUNNING: jint = 5;
    pub const INTERNAL_ERROR: jint = 100;
}

struct ServerState {
    runtime: tokio::runtime::Runtime,
    server_handle: JoinHandle<()>,
    shutdown_tx: Option<ShutdownSignal>,
}

static SERVER: OnceLock<AsyncMutex<Option<ServerState>>> = OnceLock::new();

fn state() -> &'static AsyncMutex<Option<ServerState>> {
    SERVER.get_or_init(|| AsyncMutex::new(None))
}

fn current_thread_name() -> Option<String> {
    std::thread::current().name().map(|s| s.to_string())
}

/// Start the server.
///
/// # Safety
#[no_mangle]
pub extern "system" fn Java_git_shin_rakuyomi_1bridge_RakuyomiServer_nativeStart<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    home_path: JString<'caller>,
    port: jint,
) -> jint {
    crate::init_logging();
    shared::usecases::install_update::cleanup_update_backup();

    // Store JVM for callbacks
    unowned_env
        .with_env(|env| {
            if let Ok(vm) = env.get_java_vm() {
                let _ = JAVA_VM.set(vm);
            }
            // Cache the class reference to avoid ClassLoader issues in background threads
            let class_name = jni::jni_str!("git/shin/rakuyomi_bridge/RakuyomiServer");
            if let Ok(cls) = env.find_class(class_name) {
                match env.new_global_ref(cls) {
                    Ok(global_cls) => {
                        let _ = SERVER_CLASS.set(global_cls);
                    }
                    Err(e) => error!("failed to create global ref for RakuyomiServer class: {e}"),
                }
            } else {
                error!("failed to find RakuyomiServer class");
            }
            Ok::<(), jni::errors::Error>(())
        })
        .resolve::<LogErrorAndDefault>();

    // Hook shared::source::wasm_imports::net::NET_SEND
    let _ = shared::source::wasm_imports::net::NET_SEND.set(|_token, builder| {
        tokio::runtime::Handle::current().block_on(bridge_net_send(builder))
    });

    let _ = shared::cloudflare::SOLVER.set(bridge_solve_challenge);

    let home_path_str: String = unowned_env
        .with_env(|_env| -> jni::errors::Result<String> {
            if home_path.is_null() {
                Ok(String::new())
            } else {
                Ok(home_path.to_string())
            }
        })
        .resolve::<LogErrorAndDefault>();

    let home_path = if home_path_str.is_empty() {
        PathBuf::from(".")
    } else {
        PathBuf::from(&home_path_str)
    };

    let mut guard = match state().try_lock() {
        Ok(g) => g,
        Err(_) => {
            error!("server state lock is busy");
            return status::INTERNAL_ERROR;
        }
    };

    if guard.is_some() {
        return status::ALREADY_RUNNING;
    }

    // Force the listener to TCP because we are inside an Android app
    // where Unix domain sockets are not available across processes.
    std::env::set_var("RAKUYOMI_TCP_PORT", port.to_string());

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("rakuyomi-jni")
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            error!("failed to build tokio runtime: {e}");
            return status::RUNTIME_INIT_FAILED;
        }
    };

    let (tx, rx) = shutdown_pair();
    let home_path_for_task = home_path.clone();
    let server_handle = runtime.spawn(async move {
        match pick_listener().await {
            Ok(listener) => match crate::build_state(home_path_for_task).await {
                Ok(state) => {
                    let app = crate::build_router(state);
                    match listener {
                        crate::listener::ResolvedListener::Tcp(l) => {
                            let shutdown = async move {
                                let _ = rx.await;
                            };
                            if let Err(e) =
                                axum::serve(l, app).with_graceful_shutdown(shutdown).await
                            {
                                error!("server error: {e}");
                            }
                        }
                        crate::listener::ResolvedListener::Unix(l, _) => {
                            let shutdown = async move {
                                let _ = rx.await;
                            };
                            if let Err(e) =
                                axum::serve(l, app).with_graceful_shutdown(shutdown).await
                            {
                                error!("server error: {e}");
                            }
                        }
                    }
                }
                Err(e) => error!("failed to build state: {e}"),
            },
            Err(e) => error!("failed to pick listener: {e}"),
        }
    });

    *guard = Some(ServerState {
        runtime,
        server_handle,
        shutdown_tx: Some(tx),
    });

    log_start(&home_path, port);
    status::OK
}

fn log_start(home_path: &std::path::Path, port: jint) {
    let thread = current_thread_name().unwrap_or_else(|| "unknown".into());
    log::info!(
        "rakuyomi server started on thread={thread} home={} port={port}",
        home_path.display()
    );
}

/// Stop the server. Safe to call even when no server is running.
#[no_mangle]
pub extern "system" fn Java_git_shin_rakuyomi_1bridge_RakuyomiServer_nativeStop<'caller>(
    _unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
) -> jint {
    crate::init_logging();
    let mut guard = match state().try_lock() {
        Ok(g) => g,
        Err(_) => return status::INTERNAL_ERROR,
    };

    let Some(mut server) = guard.take() else {
        return status::NOT_RUNNING;
    };

    if let Some(tx) = server.shutdown_tx.take() {
        let _ = tx.send(());
    }

    // Best-effort: wait for graceful shutdown, then abort.
    let timeout = SHUTDOWN_TIMEOUT.min(Duration::from_secs(2));
    let _ = server
        .runtime
        .block_on(async { tokio::time::timeout(timeout, &mut server.server_handle).await });

    // If the server task didn't exit in time, abort it.
    server.server_handle.abort();

    // Drop the runtime, which cancels any remaining tasks.
    drop(server.runtime);

    log::info!("rakuyomi server stopped");
    status::OK
}

/// Poll for any new log entries.
#[no_mangle]
pub extern "system" fn Java_git_shin_rakuyomi_1bridge_RakuyomiServer_nativePollLogs<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
) -> jstring {
    let logs = if let Ok(mut queue) = log_queue().lock() {
        if queue.is_empty() {
            return std::ptr::null_mut();
        }
        let all_logs = queue.join(";");
        queue.clear();
        all_logs
    } else {
        return std::ptr::null_mut();
    };

    unowned_env
        .with_env(|env| {
            let jstr = env.new_string(logs)?;
            Ok::<jstring, jni::errors::Error>(jstr.into_raw())
        })
        .resolve::<LogErrorAndDefault>()
}

/// Send response back to Rust.
#[no_mangle]
pub extern "system" fn Java_git_shin_rakuyomi_1bridge_RakuyomiServer_nativeSendNetworkResponse<
    'caller,
>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    request_id: jlong,
    status_code: jint,
    headers_json: JString<'caller>,
    body: JByteArray<'caller>,
) {
    let headers: std::collections::HashMap<String, String> = unowned_env
        .with_env(|_env| {
            let s = headers_json.to_string();
            Ok::<std::collections::HashMap<String, String>, jni::errors::Error>(
                serde_json::from_str(&s).unwrap_or_default(),
            )
        })
        .resolve::<LogErrorAndDefault>();

    let body_vec = if !body.is_null() {
        unowned_env
            .with_env(|env| Ok::<Vec<u8>, jni::errors::Error>(env.convert_byte_array(body)?))
            .resolve::<LogErrorAndDefault>()
    } else {
        Vec::new()
    };

    if let Ok(mut pending) = net_pending().lock() {
        if let Some(tx) = pending.remove(&(request_id as u64)) {
            let _ = tx.send(Ok(NetworkResponse {
                status_code: status_code as u16,
                headers,
                body: Some(body_vec),
            }));
        }
    }
}

/// Send error back to Rust.
#[no_mangle]
pub extern "system" fn Java_git_shin_rakuyomi_1bridge_RakuyomiServer_nativeSendNetworkError<
    'caller,
>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    request_id: jlong,
    error_msg: JString<'caller>,
) {
    let err = unowned_env
        .with_env(|_env| Ok::<String, jni::errors::Error>(error_msg.to_string()))
        .resolve::<LogErrorAndDefault>();

    if let Ok(mut pending) = net_pending().lock() {
        if let Some(tx) = pending.remove(&(request_id as u64)) {
            let _ = tx.send(Err(err));
        }
    }
}

/// Result of a Cloudflare check window: the cookies and User-Agent of the
/// browser, or the reason it was not passed (`error` not null).
#[no_mangle]
pub extern "system" fn Java_git_shin_rakuyomi_1bridge_RakuyomiServer_nativeSendChallengeResult<
    'caller,
>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    request_id: jlong,
    cookies: JString<'caller>,
    user_agent: JString<'caller>,
    error_msg: JString<'caller>,
) {
    let result = unowned_env
        .with_env(|_env| {
            let text = |s: &JString<'_>| (!s.is_null()).then(|| s.to_string());
            Ok::<_, jni::errors::Error>(Some(match text(&error_msg) {
                Some(err) => Err(err),
                None => Ok(shared::cloudflare::SolvedChallenge {
                    cookies: text(&cookies).unwrap_or_default(),
                    user_agent: text(&user_agent).unwrap_or_default(),
                }),
            }))
        })
        .resolve::<LogErrorAndDefault>()
        .unwrap_or_else(|| Err("failed to read the answer of the Bridge".to_string()));

    if let Some(tx) = challenge_pending()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&(request_id as u64))
    {
        let _ = tx.send(result);
    }
}

/// Returns 1 if a server is currently running, 0 otherwise.
#[no_mangle]
pub extern "system" fn Java_git_shin_rakuyomi_1bridge_RakuyomiServer_nativeIsRunning<'caller>(
    _unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
) -> jint {
    match state().try_lock() {
        Ok(g) => {
            if g.is_some() {
                1
            } else {
                0
            }
        }
        Err(_) => -1,
    }
}
