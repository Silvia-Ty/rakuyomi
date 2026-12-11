//! A `tokio::sync::Mutex` that says who holds it.
//!
//! The shared state of the server (source manager, chapter storage,
//! settings, jobs) sits behind these locks. When KOReader hangs on a request
//! the question is which lock it waited for and who held it; this mutex
//! remembers the code location and the [log context](crate::log_context) of
//! the holder and logs:
//!
//! * a wait of more than [`SLOW_WAIT`], with the holder,
//! * a hold of more than [`LONG_HOLD`], with where it was taken,
//! * every wait and hold in the debug mode.
//!
//! Waits are also recorded as steps of the running work.

use std::ops::{Deref, DerefMut};
use std::panic::Location;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use crate::log_context;

/// Waiting longer than this for a lock is logged.
pub const SLOW_WAIT: Duration = Duration::from_millis(200);
/// Holding a lock longer than this is logged.
pub const LONG_HOLD: Duration = Duration::from_secs(1);

pub struct TrackedMutex<T> {
    inner: Arc<tokio::sync::Mutex<T>>,
    meta: Arc<Meta>,
}

/// The name of a mutex and who holds it.
struct Meta {
    name: &'static str,
    holder: StdMutex<Option<Holder>>,
}

#[derive(Clone)]
struct Holder {
    location: &'static Location<'static>,
    context: Option<String>,
    since: Instant,
}

impl Holder {
    fn describe(&self) -> String {
        format!(
            "{}:{}{} for {} ms",
            self.location.file(),
            self.location.line(),
            self.context
                .as_deref()
                .map(|id| format!(" ({id})"))
                .unwrap_or_default(),
            self.since.elapsed().as_millis()
        )
    }
}

impl Meta {
    fn holder(&self) -> Option<Holder> {
        self.holder
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn waited(&self, location: &Location, waited: Duration, holder: Option<Holder>) {
        log_context::record_step(format!("wait for lock {}", self.name), waited);
        if waited < SLOW_WAIT && !log_context::debug() {
            return;
        }
        let line = format!(
            "waited {} ms for lock {} at {}:{}; it was held by {}",
            waited.as_millis(),
            self.name,
            location.file(),
            location.line(),
            holder
                .map(|holder| holder.describe())
                .unwrap_or_else(|| "unknown".to_string())
        );
        if waited >= SLOW_WAIT {
            log::warn!("{line}");
        } else {
            log::debug!("{line}");
        }
    }

    fn acquired(self: &Arc<Self>, location: &'static Location<'static>) -> Hold {
        let since = Instant::now();
        *self.holder.lock().unwrap_or_else(|e| e.into_inner()) = Some(Holder {
            location,
            context: log_context::current_id(),
            since,
        });
        Hold {
            meta: self.clone(),
            location,
            since,
        }
    }
}

/// A taken lock; dropping it logs a long hold and forgets the holder.
struct Hold {
    meta: Arc<Meta>,
    location: &'static Location<'static>,
    since: Instant,
}

impl Drop for Hold {
    fn drop(&mut self) {
        *self.meta.holder.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let held = self.since.elapsed();
        if held < LONG_HOLD && (!log_context::debug() || held < Duration::from_millis(1)) {
            return;
        }
        let line = format!(
            "lock {} was held {} ms, taken at {}:{}",
            self.meta.name,
            held.as_millis(),
            self.location.file(),
            self.location.line()
        );
        if held >= LONG_HOLD {
            log::warn!("{line}");
        } else {
            log::debug!("{line}");
        }
    }
}

impl<T> TrackedMutex<T> {
    /// A mutex called `name` in the log.
    pub fn new(name: &'static str, value: T) -> Self {
        Self {
            inner: Arc::new(tokio::sync::Mutex::new(value)),
            meta: Arc::new(Meta {
                name,
                holder: StdMutex::new(None),
            }),
        }
    }

    /// Locks the mutex, see [`tokio::sync::Mutex::lock`].
    #[track_caller]
    pub fn lock(&self) -> impl std::future::Future<Output = TrackedGuard<'_, T>> + '_ {
        let location = Location::caller();
        async move {
            let started = Instant::now();
            let guard = match self.inner.try_lock() {
                Ok(guard) => guard,
                Err(_) => {
                    let holder = self.meta.holder();
                    let guard = self.inner.lock().await;
                    self.meta.waited(location, started.elapsed(), holder);
                    guard
                }
            };
            TrackedGuard {
                _hold: self.meta.acquired(location),
                guard,
            }
        }
    }

    /// Locks the mutex from blocking code, see
    /// [`tokio::sync::Mutex::blocking_lock`].
    #[track_caller]
    pub fn blocking_lock(&self) -> TrackedGuard<'_, T> {
        let location = Location::caller();
        let started = Instant::now();
        let guard = match self.inner.try_lock() {
            Ok(guard) => guard,
            Err(_) => {
                let holder = self.meta.holder();
                let guard = self.inner.blocking_lock();
                self.meta.waited(location, started.elapsed(), holder);
                guard
            }
        };
        TrackedGuard {
            _hold: self.meta.acquired(location),
            guard,
        }
    }

    /// Locks the mutex for a guard that owns it, see
    /// [`tokio::sync::Mutex::lock_owned`].
    #[track_caller]
    pub fn lock_owned(&self) -> impl std::future::Future<Output = OwnedTrackedGuard<T>> + '_ {
        let location = Location::caller();
        async move {
            let started = Instant::now();
            let guard = match self.inner.clone().try_lock_owned() {
                Ok(guard) => guard,
                Err(_) => {
                    let holder = self.meta.holder();
                    let guard = self.inner.clone().lock_owned().await;
                    self.meta.waited(location, started.elapsed(), holder);
                    guard
                }
            };
            OwnedTrackedGuard {
                _hold: self.meta.acquired(location),
                guard,
            }
        }
    }
}

// The hold is declared first: it forgets the holder before the lock is
// released, so it never overwrites the next holder.
pub struct TrackedGuard<'a, T> {
    _hold: Hold,
    guard: tokio::sync::MutexGuard<'a, T>,
}

impl<T> Deref for TrackedGuard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> DerefMut for TrackedGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

pub struct OwnedTrackedGuard<T> {
    _hold: Hold,
    guard: tokio::sync::OwnedMutexGuard<T>,
}

impl<T> Deref for OwnedTrackedGuard<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> DerefMut for OwnedTrackedGuard<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn waits_are_recorded_with_the_holder() {
        let mutex = Arc::new(TrackedMutex::new("test", 0));
        let context = log_context::Context::new("p1");

        let held = mutex.lock().await;
        assert_eq!(
            mutex.meta.holder().map(|h| h.location.file()),
            Some(file!())
        );

        let waiting = {
            let mutex = mutex.clone();
            tokio::spawn(log_context::scope(context.clone(), async move {
                *mutex.lock().await += 1;
            }))
        };
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(held);
        waiting.await.unwrap();

        assert_eq!(*mutex.lock().await, 1);
        assert!(context.steps_summary().starts_with("wait for lock test "));
        assert!(mutex.meta.holder().is_none());
    }
}
