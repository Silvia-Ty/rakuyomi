//! Log files kept on disk.
//!
//! * Every error is appended to `errors.log`. The file is never rotated,
//!   truncated or capped, so an error that has to be fixed is still there
//!   later.
//! * Info and debug messages are only written to `rakuyomi.log` while the
//!   "save all logs" setting is on. Otherwise they stay temporary (stderr).
//!   Once `rakuyomi.log` reaches [`ALL_FILE_LIMIT`] bytes it is renamed to
//!   `rakuyomi.log.1` (replacing the older one) and a new file is begun, so
//!   it never takes more than twice that space.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter, Record};

const ERRORS_FILE: &str = "errors.log";
const ALL_FILE: &str = "rakuyomi.log";
const ALL_FILE_PREVIOUS: &str = "rakuyomi.log.1";
const ALL_FILE_LIMIT: u64 = 5 * 1024 * 1024;

/// Crates whose debug messages are written when everything is saved. Debug
/// output of third-party crates (HTTP client, runtime, ...) is far too noisy.
const OWN_TARGETS: [&str; 4] = ["server", "shared", "cbz_metadata", "wasm"];

static FILES: OnceLock<Mutex<LogFiles>> = OnceLock::new();
static SAVE_ALL: AtomicBool = AtomicBool::new(false);
static BASE_LEVEL: OnceLock<LevelFilter> = OnceLock::new();

/// An open log file and how many bytes it holds.
struct OpenLog {
    file: File,
    size: u64,
}

struct LogFiles {
    directory: Option<PathBuf>,
    errors: Option<OpenLog>,
    all: Option<OpenLog>,
    all_limit: u64,
}

impl Default for LogFiles {
    fn default() -> Self {
        Self {
            directory: None,
            errors: None,
            all: None,
            all_limit: ALL_FILE_LIMIT,
        }
    }
}

impl LogFiles {
    fn set_directory(&mut self, directory: PathBuf) {
        if fs::create_dir_all(&directory).is_err() {
            return;
        }
        self.directory = Some(directory);
        self.errors = None;
        self.all = None;
    }

    fn write(&mut self, is_error: bool, save_all: bool, line: &str) {
        let Some(directory) = self.directory.clone() else {
            return;
        };

        if is_error {
            Self::append(&mut self.errors, &directory, ERRORS_FILE, line);
        }
        if save_all {
            let full = self
                .all
                .as_ref()
                .is_some_and(|open| open.size >= self.all_limit);
            if full {
                self.all = None;
                let _ = fs::rename(directory.join(ALL_FILE), directory.join(ALL_FILE_PREVIOUS));
            }
            Self::append(&mut self.all, &directory, ALL_FILE, line);
        }
    }

    fn append(file: &mut Option<OpenLog>, directory: &std::path::Path, name: &str, line: &str) {
        if file.is_none() {
            *file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(directory.join(name))
                .ok()
                .map(|file| OpenLog {
                    size: file.metadata().map(|m| m.len()).unwrap_or(0),
                    file,
                });
        }

        if let Some(open) = file {
            if open.file.write_all(line.as_bytes()).is_err() {
                // Reopen on the next message.
                *file = None;
            } else {
                open.size += line.len() as u64;
            }
        }
    }
}

fn files() -> &'static Mutex<LogFiles> {
    FILES.get_or_init(|| Mutex::new(LogFiles::default()))
}

/// Sets the level that is printed to stderr (what `RUST_LOG` asks for).
pub fn set_base_level(level: LevelFilter) {
    let _ = BASE_LEVEL.set(level);
}

/// The level that is printed to stderr.
pub fn base_level() -> LevelFilter {
    BASE_LEVEL.get().copied().unwrap_or(LevelFilter::Info)
}

/// Sets the folder the log files are written to.
pub fn set_directory(directory: PathBuf) {
    if let Ok(mut files) = files().lock() {
        files.set_directory(directory);
    }
}

/// Turns saving of info and debug messages on or off. Errors are always saved.
pub fn set_save_all(enabled: bool) {
    SAVE_ALL.store(enabled, Ordering::Relaxed);
    // The global level has to let debug messages through while saving them.
    log::set_max_level(if enabled {
        base_level().max(LevelFilter::Debug)
    } else {
        base_level()
    });
}

/// Writes a log record to the log files, if it has to be saved.
pub fn write(record: &Record) {
    let level = record.level();
    let is_error = level == Level::Error;
    let save_all = SAVE_ALL.load(Ordering::Relaxed);

    if !is_error && !save_all {
        return;
    }

    if level > Level::Info && !OWN_TARGETS.iter().any(|t| record.target().starts_with(t)) {
        return;
    }

    let line = format!(
        "{} [{}] {}: {}\n",
        format_timestamp(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_secs() as i64)
                .unwrap_or(0)
        ),
        level,
        record.target(),
        record.args()
    );

    if let Ok(mut files) = files().lock() {
        files.write(is_error, save_all, &line);
    }
}

/// Formats seconds since the Unix epoch as a UTC timestamp.
fn format_timestamp(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);

    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = if month_part < 10 {
        month_part + 3
    } else {
        month_part - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);

    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_timestamps_in_utc() {
        assert_eq!(format_timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_timestamp(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_timestamp(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn errors_are_always_kept_and_everything_else_only_when_asked() {
        let directory = std::env::temp_dir().join(format!(
            "rakuyomi-file-log-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));

        let mut files = LogFiles::default();
        // Nothing happens until a folder is set.
        files.write(true, false, "lost\n");
        files.set_directory(directory.clone());

        files.write(true, false, "first error\n");
        files.write(false, false, "ignored\n");
        assert_eq!(
            fs::read_to_string(directory.join(ERRORS_FILE)).unwrap(),
            "first error\n"
        );
        assert!(!directory.join(ALL_FILE).exists());

        files.write(true, true, "second error\n");
        files.write(false, true, "info line\n");
        assert_eq!(
            fs::read_to_string(directory.join(ERRORS_FILE)).unwrap(),
            "first error\nsecond error\n"
        );
        assert_eq!(
            fs::read_to_string(directory.join(ALL_FILE)).unwrap(),
            "second error\ninfo line\n"
        );

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn full_log_is_moved_aside_and_errors_are_never_capped() {
        let directory = std::env::temp_dir().join(format!(
            "rakuyomi-file-log-rotate-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));

        let mut files = LogFiles {
            all_limit: 10,
            ..LogFiles::default()
        };
        files.set_directory(directory.clone());

        files.write(true, true, "123456789\n");
        files.write(true, true, "second\n");
        files.write(false, true, "third\n");

        assert_eq!(
            fs::read_to_string(directory.join(ALL_FILE_PREVIOUS)).unwrap(),
            "123456789\n"
        );
        assert_eq!(
            fs::read_to_string(directory.join(ALL_FILE)).unwrap(),
            "second\nthird\n"
        );
        assert_eq!(
            fs::read_to_string(directory.join(ERRORS_FILE)).unwrap(),
            "123456789\nsecond\n"
        );

        // A file that was already full when it was opened is moved aside
        // after the next line.
        let mut reopened = LogFiles {
            all_limit: 10,
            ..LogFiles::default()
        };
        reopened.set_directory(directory.clone());
        reopened.write(false, true, "x\n");
        reopened.write(false, true, "y\n");
        assert_eq!(
            fs::read_to_string(directory.join(ALL_FILE_PREVIOUS)).unwrap(),
            "second\nthird\nx\n"
        );
        assert_eq!(fs::read_to_string(directory.join(ALL_FILE)).unwrap(), "y\n");

        let _ = fs::remove_dir_all(&directory);
    }
}
