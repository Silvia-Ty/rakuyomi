use log::warn;
use tokio_util::sync::CancellationToken;

use crate::{
    database::Database, source::keiyoushi::InvokeTimedOut, source_score::RequestOutcome,
};

/// Records how a request to a source (search, chapters, details) ended in
/// the switches of the source (see `source_score`). `reason` is the cause of a
/// failure, kept as the last error of the source. A cancelled request
/// says nothing about the source and is not recorded.
pub async fn record_source_request(
    db: &Database,
    source_id: &str,
    outcome: RequestOutcome,
    reason: Option<&str>,
    token: &CancellationToken,
) {
    if token.is_cancelled() && outcome != RequestOutcome::Ok {
        return;
    }
    if let Err(e) = db.record_source_request(source_id, outcome, reason).await {
        warn!("failed to record request of {source_id}: {e:#}");
    }
}

/// Whether a failed source call ran out of time inside the source (a
/// keiyoushi engine call) or failed otherwise.
pub fn failure_outcome(error: &anyhow::Error) -> RequestOutcome {
    if error.chain().any(|cause| cause.is::<InvokeTimedOut>()) {
        RequestOutcome::Timeout
    } else {
        RequestOutcome::Error
    }
}
