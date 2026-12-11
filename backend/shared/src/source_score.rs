//! The record of a source: how often its last requests failed and how much
//! it is used. The search starts the sources in the order of their rank and
//! skips sources whose last requests all failed.
//!
//! Only real failures count: an error, a timeout, or a manga whose chapter
//! list comes back empty. A request that is answered counts as a success,
//! also a search without results: a source with few mangas simply does not
//! have most titles.
//!
//! The record belongs to the source, not to an action: a failed search,
//! chapter list or details request counts the same.

use serde::Serialize;

/// How many of the last requests of a source are kept.
pub const REQUESTS_KEPT: usize = 20;
/// The search skips a source whose last `FAILURES_TO_SKIP` requests all
/// failed.
pub const FAILURES_TO_SKIP: usize = 5;
/// How long an opened details page or a read chapter counts as use.
pub const RECENT_USE_SECS: i64 = 7 * 24 * 60 * 60;

/// A failed request in the stored outcomes of a source; '0' is a success.
pub const FAILED: char = '1';
pub const SUCCEEDED: char = '0';

/// How a request to a source ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestOutcome {
    Ok,
    Error,
    Timeout,
}

/// How a source is used.
#[derive(Debug, Clone, Copy, Default)]
pub struct SourceUse {
    /// A manga of the source is in the library.
    pub library: bool,
    /// A manga of the source is in a playlist.
    pub playlist: bool,
    /// The source is marked as favorite by hand.
    pub favorite: bool,
    /// Details of one of its mangas opened within 7 days.
    pub details: bool,
    /// A chapter of the source read within 7 days.
    pub read: bool,
}

/// What is known about a source.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SourceScore {
    /// How many of its last requests are recorded (at most `REQUESTS_KEPT`).
    pub requests: usize,
    /// How many of them failed.
    pub failures: usize,
    /// When a request last succeeded (Unix seconds), if ever.
    pub last_success_at: Option<i64>,
    /// The cause of the last failed request.
    pub last_error: Option<String>,
    /// A manga of the source is in the library.
    pub library: bool,
    /// A manga of the source is in a playlist.
    pub playlist: bool,
    /// The source is marked as favorite by hand.
    pub favorite: bool,
    /// Details of one of its mangas opened within 7 days.
    pub details: bool,
    /// A chapter of the source read within 7 days.
    pub read: bool,
    /// Its last `FAILURES_TO_SKIP` requests all failed: the search skips it.
    pub skipped: bool,
    /// The order of the search, highest first: use first (library,
    /// playlist or favorite, then read), then the lower failure rate. Not
    /// shown.
    pub rank: f64,
}

impl SourceScore {
    /// `outcomes` holds the last requests, oldest first, as `FAILED` and
    /// `SUCCEEDED` characters.
    pub fn new(
        outcomes: &str,
        last_success_at: Option<i64>,
        last_error: Option<String>,
        source_use: SourceUse,
    ) -> Self {
        let requests = outcomes.chars().count();
        let failures = outcomes.chars().filter(|&c| c == FAILED).count();
        let failure_rate = if requests == 0 {
            0.0
        } else {
            failures as f64 / requests as f64
        };
        let skipped = requests >= FAILURES_TO_SKIP
            && outcomes
                .chars()
                .rev()
                .take(FAILURES_TO_SKIP)
                .all(|c| c == FAILED);
        let used = source_use.library || source_use.playlist || source_use.favorite;
        let usage = if used { 2.0 } else { 0.0 } + if source_use.read { 1.0 } else { 0.0 };
        Self {
            requests,
            failures,
            last_success_at,
            last_error,
            library: source_use.library,
            playlist: source_use.playlist,
            favorite: source_use.favorite,
            details: source_use.details,
            read: source_use.read,
            skipped,
            // The failure rate (0..1) only orders sources of equal use.
            rank: usage * 2.0 - failure_rate,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(outcomes: &str) -> SourceScore {
        SourceScore::new(outcomes, None, None, SourceUse::default())
    }

    fn used(outcomes: &str, source_use: SourceUse) -> SourceScore {
        SourceScore::new(outcomes, None, None, source_use)
    }

    #[test]
    fn counts_failures_of_the_kept_requests() {
        let s = score("0110");
        assert_eq!((s.requests, s.failures), (4, 2));
        assert_eq!(score("").requests, 0);
    }

    #[test]
    fn use_ranks_before_failure_rate() {
        let used_but_failing = used(
            "1111",
            SourceUse {
                library: true,
                ..Default::default()
            },
        );
        let unused_working = score("0000");
        let unused_failing = score("0011");
        assert!(used_but_failing.rank > unused_working.rank);
        assert!(unused_working.rank > unused_failing.rank);
        let read = used(
            "",
            SourceUse {
                read: true,
                ..Default::default()
            },
        );
        assert!(used_but_failing.rank > read.rank && read.rank > unused_working.rank);
    }

    #[test]
    fn playlist_and_favorite_rank_like_the_library() {
        let library = used(
            "0000",
            SourceUse {
                library: true,
                ..Default::default()
            },
        );
        let playlist = used(
            "0000",
            SourceUse {
                playlist: true,
                ..Default::default()
            },
        );
        let favorite = used(
            "0000",
            SourceUse {
                favorite: true,
                ..Default::default()
            },
        );
        assert_eq!(library.rank, playlist.rank);
        assert_eq!(library.rank, favorite.rank);
        assert!(favorite.rank > score("0000").rank);
    }

    #[test]
    fn skipped_only_after_the_last_requests_all_failed() {
        assert!(score("0011111").skipped);
        assert!(!score("1111").skipped);
        assert!(!score("1111011").skipped);
    }
}
