//! The score of a source: how well it works and how much it is used. The
//! search starts sources in the order of their score and skips sources that
//! do not work at all.
//!
//! The switches belong to the source, not to an action: an error while
//! searching, fetching chapters or fetching details sets the same error
//! switch, and so on.

use serde::Serialize;

/// Error-free requests (of any kind) after which an error or timeout
/// switch turns off again.
pub const OK_REQUESTS_TO_CLEAR: i64 = 3;
/// How long an opened details page or a read chapter counts.
pub const RECENT_USE_SECS: i64 = 7 * 24 * 60 * 60;

const ERROR_POINTS: f64 = -1.0;
const TIMEOUT_POINTS: f64 = -1.0;
const EMPTY_POINTS_PER_SEARCH: f64 = -0.1;
const EMPTY_POINTS_MAX: f64 = -1.0;
const LIBRARY_POINTS: f64 = 2.0;
const DETAILS_POINTS: f64 = 0.0;
const READ_POINTS: f64 = 1.0;
const SCORE_MIN: f64 = -3.0;
const SCORE_MAX: f64 = 3.0;

/// How a request to a source ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestOutcome {
    Ok,
    Error,
    Timeout,
}

/// What is known about a source; every part of its score.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SourceScore {
    /// The sum of all parts, clamped to -3..+3.
    pub score: f64,
    /// "Fehler": the last requests failed.
    pub error: bool,
    /// "Timeout": a recent request ran out of time.
    pub timeout: bool,
    /// "Liefert nichts": points for searches without results (0 to -1).
    pub empty: f64,
    /// "Bibliothek": a manga of the source is in the library.
    pub library: bool,
    /// "Details": details of one of its mangas opened within 7 days.
    pub details: bool,
    /// "Gelesen": a chapter of the source read within 7 days.
    pub read: bool,
    /// Every negative switch is fully on: the search skips the source.
    pub skipped: bool,
}

impl SourceScore {
    pub fn new(
        error: bool,
        timeout: bool,
        empty_searches: i64,
        library: bool,
        details: bool,
        read: bool,
    ) -> Self {
        let empty = (empty_searches as f64 * EMPTY_POINTS_PER_SEARCH).max(EMPTY_POINTS_MAX);
        let negative = if error { ERROR_POINTS } else { 0.0 }
            + if timeout { TIMEOUT_POINTS } else { 0.0 }
            + empty;
        let positive = if library { LIBRARY_POINTS } else { 0.0 }
            + if details { DETAILS_POINTS } else { 0.0 }
            + if read { READ_POINTS } else { 0.0 };
        // Rounded to tenths: -0.1 steps summed up must still reach -1 and -3.
        let negative = (negative * 10.0).round() / 10.0;
        Self {
            score: (negative + positive).clamp(SCORE_MIN, SCORE_MAX),
            error,
            timeout,
            empty,
            library,
            details,
            read,
            skipped: negative <= SCORE_MIN,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_add_up_and_clamp() {
        assert_eq!(SourceScore::default().score, 0.0);
        assert_eq!(
            SourceScore::new(true, false, 0, false, false, false).score,
            -1.0
        );
        assert_eq!(
            SourceScore::new(false, false, 3, false, false, false).score,
            -0.3
        );
        assert_eq!(
            SourceScore::new(false, false, 25, false, false, false).score,
            -1.0
        );
        assert_eq!(
            SourceScore::new(false, false, 0, true, true, true).score,
            3.0
        );
        assert_eq!(
            SourceScore::new(true, true, 10, true, false, false).score,
            -1.0
        );
    }

    #[test]
    fn skipped_only_when_every_negative_is_on() {
        assert!(SourceScore::new(true, true, 10, true, true, true).skipped);
        assert!(!SourceScore::new(true, true, 9, false, false, false).skipped);
        assert!(!SourceScore::new(true, false, 10, false, false, false).skipped);
    }
}
