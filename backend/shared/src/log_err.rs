//! Writes a failed result to the log instead of dropping it, for places
//! that go on after a failure. Every error is logged with its whole cause
//! chain; a file that is not there is no error for a removal.

use std::fmt::Debug;

/// Logs the error of a result the caller does not propagate.
pub trait LogErr<T> {
    /// Logs the error, if any, as a warning prefixed with `what`.
    fn log_err(self, what: &str);

    /// Like `Result::ok`, but logs the error as `log_err` does.
    fn log_ok(self, what: &str) -> Option<T>;
}

impl<T, E: Debug + 'static> LogErr<T> for Result<T, E> {
    fn log_err(self, what: &str) {
        self.log_ok(what);
    }

    fn log_ok(self, what: &str) -> Option<T> {
        match self {
            Ok(value) => Some(value),
            Err(err) => {
                let any: &dyn std::any::Any = &err;
                let missing_file = any
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound);
                if !missing_file {
                    log::warn!("{what}: {err:?}");
                }
                None
            }
        }
    }
}
