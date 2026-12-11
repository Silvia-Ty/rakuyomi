use std::sync::Arc;

use crate::tracked_mutex::TrackedMutex;
use anyhow::{bail, Result};

use crate::{
    model::{InstallOutcome, PreviewOutcome, SourceId},
    settings::SourceList,
    source_manager::SourceManager,
};

/// Loads a source from a source list to be looked at before installing it.
///
/// The source is installed like any other one and then marked as preview:
/// it is reachable by id (search, details, chapters, reading) but not listed
/// as installed, and it is removed again by [`discard_preview`] or at the
/// next start. Only one preview exists at a time; an earlier one is
/// discarded first. Installing the source, adding one of its mangas to the
/// library or downloading its chapters keeps it (see
/// [`SourceManager::keep_preview`]).
///
/// A multi-source keiyoushi APK without `languages` returns
/// [`PreviewOutcome::SelectionRequired`], like installing it.
pub async fn preview_source(
    arc_manager: &Arc<TrackedMutex<SourceManager>>,
    source_lists: &[SourceList],
    source_id: SourceId,
    source_of_source: String,
    languages: Option<Vec<String>>,
) -> Result<PreviewOutcome> {
    {
        let mut manager = arc_manager.lock().await;
        manager.discard_preview()?;
        if manager.installed_file_of(&source_id).is_some() {
            bail!("source '{}' is already installed", source_id.value());
        }
    }

    let outcome = crate::usecases::install_source(
        arc_manager,
        source_lists,
        source_id.clone(),
        source_of_source,
        languages,
        None,
    )
    .await?;

    if let InstallOutcome::SelectionRequired { name, languages } = outcome {
        return Ok(PreviewOutcome::SelectionRequired { name, languages });
    }

    let source_ids = arc_manager.lock().await.mark_preview(&source_id)?;

    Ok(PreviewOutcome::Previewed { source_ids })
}

/// Removes the source of the current preview, if there is one.
pub async fn discard_preview(arc_manager: &Arc<TrackedMutex<SourceManager>>) -> Result<()> {
    arc_manager.lock().await.discard_preview()
}
