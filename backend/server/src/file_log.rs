//! Log files kept on disk.
//!
//! * Every error is appended to `errors.log`. The file is never rotated,
//!   truncated or capped, so an error that has to be fixed is still there
//!   later.
//! * `rakuyomi.log` gets warnings and errors, which includes slow requests,
//!   long waits for locks and failed network requests. The setting "Log
//!   level" adds more: "Debug" everything of rakuyomi (every request with
//!   its steps, every network request with headers and answer, every lock)
//!   and the info output of other crates; "All" also their debug output.
//! * Once `rakuyomi.log` reaches [`ALL_FILE_LIMIT`] bytes it becomes
//!   `rakuyomi.log.1`, the older ones move up to `rakuyomi.log.32`, and the
//!   oldest is dropped, so the log never takes more than
//!   [`ALL_FILES_KEPT`] times that space.
//!
//! Each line has the time in UTC with milliseconds, the level, the log
//! context (`p12` for a request of the plugin, `job-...` for a job, see
//! `shared::log_context`) and where it was written.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use log::{Level, LevelFilter, Record};
use shared::settings::LogLevel;

const ERRORS_FILE: &str = "errors.log";
const ALL_FILE: &str = "rakuyomi.log";
const ALL_FILE_LIMIT: u64 = 10 * 1024 * 1024;
/// `rakuyomi.log` and `rakuyomi.log.1` to `rakuyomi.log.32`.
const ALL_FILES_KEPT: usize = 33;

/// Crates whose trace messages are written in the debug mode. Other crates
/// (HTTP client, runtime, database, ...) are written up to debug messages.
const OWN_TARGETS: [&str; 5] = ["server", "shared", "cbz_metadata", "wasm", "plugin"];

static FILES: OnceLock<Mutex<LogFiles>> = OnceLock::new();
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

/// The name of the `index`th older `rakuyomi.log` (0 is the current one).
fn all_file_name(index: usize) -> String {
    if index == 0 {
        ALL_FILE.to_string()
    } else {
        format!("{ALL_FILE}.{index}")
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

    fn write(&mut self, is_error: bool, line: &str) {
        let Some(directory) = self.directory.clone() else {
            return;
        };

        if is_error {
            Self::append(&mut self.errors, &directory, ERRORS_FILE, line);
        }
        let full = self
            .all
            .as_ref()
            .is_some_and(|open| open.size >= self.all_limit);
        if full {
            self.all = None;
            Self::rotate(&directory);
        }
        Self::append(&mut self.all, &directory, ALL_FILE, line);
    }

    /// Moves every `rakuyomi.log` one place up, dropping the oldest.
    fn rotate(directory: &Path) {
        let _ = fs::remove_file(directory.join(all_file_name(ALL_FILES_KEPT - 1)));
        for index in (0..ALL_FILES_KEPT - 1).rev() {
            let _ = fs::rename(
                directory.join(all_file_name(index)),
                directory.join(all_file_name(index + 1)),
            );
        }
    }

    fn append(file: &mut Option<OpenLog>, directory: &Path, name: &str, line: &str) {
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

/// The log level of the setting, see [`set_level`].
static LOG_LEVEL: Mutex<LogLevel> = Mutex::new(LogLevel::Normal);

fn log_level() -> LogLevel {
    LOG_LEVEL.lock().map(|level| *level).unwrap_or_default()
}

/// Sets how much is written to `rakuyomi.log`.
pub fn set_level(level: LogLevel) {
    let was = LOG_LEVEL
        .lock()
        .map(|mut current| std::mem::replace(&mut *current, level))
        .unwrap_or_default();
    shared::log_context::set_debug(level.is_debug());
    // The global level has to let every message through that is saved.
    log::set_max_level(if level.is_debug() {
        LevelFilter::Trace
    } else {
        base_level().max(LevelFilter::Warn)
    });
    if was != level {
        log::warn!("log level switched from {was:?} to {level:?}");
    }
}

/// Whether a message is written to `rakuyomi.log`.
fn is_saved(level: Level, target: &str, log_level: LogLevel) -> bool {
    let own = OWN_TARGETS.iter().any(|own| target.starts_with(own));
    match log_level {
        LogLevel::Normal => level <= Level::Warn,
        LogLevel::Debug => own || level <= Level::Info,
        LogLevel::All => own || level <= Level::Debug,
    }
}

/// Writes a log record to the log files, if it has to be saved.
pub fn write(record: &Record) {
    let level = record.level();
    if !is_saved(level, record.target(), log_level()) {
        return;
    }

    let context = shared::log_context::current_id()
        .map(|id| format!(" [{id}]"))
        .unwrap_or_default();
    let line = format!(
        "{} [{}]{context} {}: {}\n",
        format_timestamp(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_millis() as i64)
                .unwrap_or(0)
        ),
        level,
        record.target(),
        record.args()
    );

    if let Ok(mut files) = files().lock() {
        files.write(level == Level::Error, &line);
    }
}

/// Formats milliseconds since the Unix epoch as a UTC timestamp.
fn format_timestamp(millis: i64) -> String {
    let secs = millis.div_euclid(1_000);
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
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60,
        millis.rem_euclid(1_000)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_directory(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "rakuyomi-file-log-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn formats_timestamps_in_utc() {
        assert_eq!(format_timestamp(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            format_timestamp(1_700_000_000_042),
            "2023-11-14T22:13:20.042Z"
        );
        assert_eq!(
            format_timestamp(951_782_400_999),
            "2000-02-29T00:00:00.999Z"
        );
    }

    #[test]
    fn what_is_saved_depends_on_the_log_level() {
        assert!(is_saved(Level::Warn, "hyper", LogLevel::Normal));
        assert!(!is_saved(Level::Info, "server", LogLevel::Normal));

        assert!(is_saved(Level::Trace, "shared::net_log", LogLevel::Debug));
        assert!(is_saved(Level::Info, "hyper", LogLevel::Debug));
        assert!(!is_saved(
            Level::Debug,
            "html5ever::tree_builder",
            LogLevel::Debug
        ));

        assert!(is_saved(Level::Trace, "shared::net_log", LogLevel::All));
        assert!(is_saved(Level::Debug, "hyper", LogLevel::All));
        assert!(!is_saved(Level::Trace, "hyper", LogLevel::All));
    }

    #[test]
    fn errors_go_to_both_files() {
        let directory = test_directory("errors");

        let mut files = LogFiles::default();
        // Nothing happens until a folder is set.
        files.write(true, "lost\n");
        files.set_directory(directory.clone());

        files.write(true, "an error\n");
        files.write(false, "a warning\n");
        assert_eq!(
            fs::read_to_string(directory.join(ERRORS_FILE)).unwrap(),
            "an error\n"
        );
        assert_eq!(
            fs::read_to_string(directory.join(ALL_FILE)).unwrap(),
            "an error\na warning\n"
        );

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn full_log_moves_up_and_the_oldest_is_dropped() {
        let directory = test_directory("rotate");

        let mut files = LogFiles {
            all_limit: 3,
            ..LogFiles::default()
        };
        files.set_directory(directory.clone());

        for index in 0..=ALL_FILES_KEPT {
            files.write(index == 0, &format!("{index:02}\n"));
        }

        // Line 00 was dropped, 01 is the oldest kept, the last one is the
        // current one.
        assert!(!directory.join(all_file_name(ALL_FILES_KEPT)).exists());
        assert_eq!(
            fs::read_to_string(directory.join(all_file_name(ALL_FILES_KEPT - 1))).unwrap(),
            "01\n"
        );
        assert_eq!(
            fs::read_to_string(directory.join(ALL_FILE)).unwrap(),
            format!("{ALL_FILES_KEPT:02}\n")
        );
        // errors.log is never rotated.
        assert_eq!(
            fs::read_to_string(directory.join(ERRORS_FILE)).unwrap(),
            "00\n"
        );

        // A file that was already full when it was opened is moved aside
        // after the next line.
        let mut reopened = LogFiles {
            all_limit: 3,
            ..LogFiles::default()
        };
        reopened.set_directory(directory.clone());
        reopened.write(false, "x\n");
        reopened.write(false, "y\n");
        assert_eq!(
            fs::read_to_string(directory.join(all_file_name(1))).unwrap(),
            format!("{ALL_FILES_KEPT:02}\nx\n")
        );
        assert_eq!(fs::read_to_string(directory.join(ALL_FILE)).unwrap(), "y\n");

        let _ = fs::remove_dir_all(&directory);
    }
}
