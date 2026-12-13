//! LNReader plugins name no language, the source list they come from does.
//! Installing stores it with the source; sources installed without it are
//! completed from the configured lists.

use std::{collections::HashMap, sync::Arc};

use anyhow::{Context, Result};
use serde_json::Value;

use crate::{
    languages,
    model::SourceId,
    settings::{SourceList, SourceListType},
    source_manager::SourceManager,
    tracked_mutex::TrackedMutex,
    usecases::{
        fetch_source_list::fetch_source_list_cached,
        resolve_source_list::{resolve_source_list, source_list_key},
    },
};

/// Completes the languages of installed LNReader sources and returns how many
/// it completed. The lists are only loaded when a language is missing.
pub async fn fill_source_languages(
    source_lists: Vec<SourceList>,
    source_manager: Arc<TrackedMutex<SourceManager>>,
) -> Result<usize> {
    let mut missing = source_manager
        .lock()
        .await
        .lnreader_sources_without_language();
    if missing.is_empty() {
        return Ok(0);
    }

    let client = crate::tls::client_builder()
        .build()
        .context("failed to create HTTP client")?;
    let mut found = Vec::new();
    for source_list in source_lists
        .iter()
        .filter(|list| list.source_type == SourceListType::LnReader)
    {
        let key = source_list_key(source_list);
        if !missing.values().any(|from| *from == key) {
            continue;
        }
        let url = resolve_source_list(source_list).await;
        match fetch_source_list_cached(&client, &url, false).await {
            Ok(list) => found.extend(languages_in_list(&list, &key, &mut missing)),
            Err(error) => log::warn!("no languages from {url}: {error:#}"),
        }
    }

    let count = found.len();
    crate::log_context::spawn_blocking(move || {
        // one source per lock, so requests are answered in between
        for (id, languages) in found {
            let id = SourceId::new(id);
            if let Err(error) = source_manager.blocking_lock().set_lnreader_languages(
                &id,
                languages,
                &source_manager,
            ) {
                log::warn!("couldn't store the language of {}: {error:#}", id.value());
            }
        }
    })
    .await
    .context("storing the source languages stopped")?;

    Ok(count)
}

/// The languages the list `key` names for the sources in `missing`, which it
/// takes them out of.
fn languages_in_list(
    list: &Value,
    key: &str,
    missing: &mut HashMap<String, String>,
) -> Vec<(String, Vec<String>)> {
    let entries = list.as_array().or_else(|| list.get("sources")?.as_array());
    entries
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = entry.get("id")?.as_str()?;
            if missing.get(id).map(String::as_str) != Some(key) {
                return None;
            }
            let languages = languages::installed_values(entry.get("lang")?.as_str()?);
            if languages.is_empty() {
                return None;
            }
            missing.remove(id);
            Some((id.to_string(), languages))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sources_of_the_list_get_its_language() {
        let list = serde_json::json!([
            {"id": "atsumaru", "lang": "English"},
            {"id": "other", "lang": "English"},
            {"id": "nolang"},
        ]);
        let mut missing = HashMap::from([
            ("atsumaru".to_string(), "owner/repo".to_string()),
            ("other".to_string(), "someone/else".to_string()),
            ("nolang".to_string(), "owner/repo".to_string()),
        ]);

        let found = languages_in_list(&list, "owner/repo", &mut missing);

        assert_eq!(found, [("atsumaru".to_string(), vec!["en".to_string()])]);
        assert_eq!(missing.len(), 2);
    }
}
