use anyhow::{Context, Result};

use crate::model::{ContentType, SourceId, SourceInformation};
use crate::settings::{SourceList, SourceListType};
use crate::usecases::fetch_source_list::{expand_keiyoushi_ids, fetch_source_list_cached};
use crate::usecases::resolve_source_list::{resolve_source_list, source_list_key};
use serde_json::Value;

/// Anime sources the last [`list_available_sources`] call left out.
static HIDDEN_ANIME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many anime sources the last listing hid (rakuyomi cannot run them).
pub fn hidden_anime_count() -> usize {
    HIDDEN_ANIME.load(std::sync::atomic::Ordering::Relaxed)
}

/// Lists the sources published by every configured source list.
///
/// A source list that cannot be fetched or parsed (dead URL, HTML error page
/// instead of an index, malformed JSON) is skipped and logged instead of
/// failing the whole call: one broken list used to make the "available
/// sources" screen unusable for every other list the user had configured.
/// The call only fails when *no* list could be loaded, which keeps the
/// frontend's offline / reconnect handling (it retries on error) working
/// when there is simply no network.
pub async fn list_available_sources(
    source_lists: Vec<SourceList>,
) -> Result<Vec<SourceInformation>> {
    let mut source_informations: Vec<SourceInformation> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    HIDDEN_ANIME.store(0, std::sync::atomic::Ordering::Relaxed);

    for source_list in source_lists {
        match fetch_sources_of_list(&source_list).await {
            Ok(mut sources) => source_informations.append(&mut sources),
            Err(error) => {
                log::warn!(
                    "skipping unavailable source list {} ({:?}): {error:#}",
                    source_list.url,
                    source_list.source_type
                );
                failures.push(format!("{}: {error:#}", source_list.url));
            }
        }
    }

    if source_informations.is_empty() && !failures.is_empty() {
        anyhow::bail!(
            "failed to load every configured source list:\n{}",
            failures.join("\n")
        );
    }

    source_informations.sort_by_key(|source| source.name.clone());

    Ok(source_informations)
}

/// Fetches and normalises the sources published by a single source list.
async fn fetch_sources_of_list(source_list: &SourceList) -> Result<Vec<SourceInformation>> {
    let resolved_list = resolve_source_list(source_list).await;
    let key = source_list_key(source_list);

    let client = crate::tls::client_builder()
        .build()
        .with_context(|| "failed to create HTTP client".to_string())?;
    let value = fetch_source_list_cached(&client, &resolved_list, true).await?;

    // Try both formats
    let entries = if value.is_array() {
        normalize_ids(value)
    } else if let Some(arr) = value.get("sources").and_then(|v| v.as_array()) {
        normalize_ids(Value::Array(arr.clone()))
    } else {
        anyhow::bail!(
            "unexpected JSON format for source list at {}: {}",
            resolved_list,
            value
        );
    };
    let Value::Array(entries) = entries else {
        unreachable!("normalize_ids keeps arrays");
    };

    let mut sources = Vec::with_capacity(entries.len());
    let mut anime = 0;
    for entry in entries {
        let content_type = content_type_of(&source_list.source_type, &entry);
        // rakuyomi cannot run anime extensions (installing them is refused),
        // so the catalog does not offer them.
        if content_type == ContentType::Anime {
            anime += 1;
            continue;
        }
        let nsfw = is_certainly_nsfw(&source_list.source_type, &entry);
        let mut src = serde_json::from_value::<SourceInformation>(entry)?;
        src.source_of_source = Some(key.clone());
        src.content_type = content_type;
        src.nsfw = nsfw;
        sources.push(src);
    }
    HIDDEN_ANIME.fetch_add(anime, std::sync::atomic::Ordering::Relaxed);
    if anime > 0 {
        log::info!(
            "source list {}: {anime} anime sources hidden (not supported)",
            source_list.url
        );
    }

    // Keiyoushi publishes one entry per bundled source language under the
    // same package id; multi-source extensions get `<pkg>:<lang>` ids so
    // entries match the sources installing them produces.
    if source_list.source_type == SourceListType::Keiyoushi {
        let mut entries = sources
            .iter()
            .map(|src| (src.id.value().to_string(), src.languages.first().cloned()))
            .collect::<Vec<_>>();
        expand_keiyoushi_ids(&mut entries);
        for (src, (id, _)) in sources.iter_mut().zip(entries) {
            src.id = SourceId::new(id);
        }
    }

    Ok(sources)
}

/// What a catalog entry serves. A field of the entry wins: MangaYomi's
/// `itemType` (`0` manga, `1` anime, `2` novel), or else its older
/// `isManga` (`true` manga; `false` only says "not manga", so it stays
/// unknown). Otherwise the catalog format decides where it can only hold one
/// kind: Aidoku and keiyoushi serve manga, LNReader serves novels.
fn content_type_of(list_type: &SourceListType, entry: &Value) -> ContentType {
    if let Some(item_type) = entry.get("itemType") {
        return match item_type.as_u64() {
            Some(0) => ContentType::Manga,
            Some(1) => ContentType::Anime,
            Some(2) => ContentType::Novel,
            _ => ContentType::Unknown,
        };
    }
    if let Some(is_manga) = entry.get("isManga") {
        return match is_manga.as_bool() {
            Some(true) => ContentType::Manga,
            _ => ContentType::Unknown,
        };
    }
    match list_type {
        SourceListType::Aidoku | SourceListType::Keiyoushi => ContentType::Manga,
        SourceListType::LnReader => ContentType::Novel,
        SourceListType::Mangayomi => ContentType::Unknown,
    }
}

/// Whether a catalog entry is certainly NSFW (what the "SFW mode" filter
/// hides). "Contains NSFW" or "mixed" ratings are not certain, except where
/// the format only knows yes or no (decided by the user):
/// - Aidoku: `contentRating` (or the older `nsfw`) `2`, "primarily NSFW";
/// - keiyoushi: `nsfw` `1` in JSON indexes, `contentWarning` `3` (NSFW) in
///   the protobuf index, where `2` is "mixed";
/// - MangaYomi: `isNsfw` `true`;
/// - LNReader publishes no rating.
fn is_certainly_nsfw(list_type: &SourceListType, entry: &Value) -> bool {
    let number = |field: &str| entry.get(field).and_then(Value::as_u64);
    match list_type {
        SourceListType::Aidoku => number("contentRating").or_else(|| number("nsfw")) == Some(2),
        SourceListType::Keiyoushi => {
            number("contentWarning") == Some(3)
                || (entry.get("contentWarning").is_none() && number("nsfw") == Some(1))
        }
        SourceListType::Mangayomi => entry.get("isNsfw").and_then(Value::as_bool) == Some(true),
        SourceListType::LnReader => false,
    }
}

/// MangaYomi index entries publish numeric ids (`"id": 638504049`) and
/// keiyoushi index entries publish the extension package as `pkg`; the
/// shared `SourceInformation` model expects a string id, so both are
/// normalised here before deserialisation.
fn normalize_ids(value: Value) -> Value {
    let Value::Array(items) = value else {
        return value;
    };
    Value::Array(
        items
            .into_iter()
            .map(|item| {
                let Value::Object(mut map) = item else {
                    return item;
                };
                if let Some(Value::Number(n)) = map.get("id") {
                    if let Some(s) = n.as_i64().map(|n| n.to_string()) {
                        map.insert("id".to_string(), Value::String(s));
                    }
                } else if let Some(Value::String(pkg)) = map.get("pkg") {
                    map.insert("id".to_string(), Value::String(pkg.clone()));
                }
                Value::Object(map)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    #[test]
    fn normalize_ids_stringifies_mangayomi_numeric_ids() {
        let value = serde_json::json!([
            {"id": 638504049, "name": "Madara Fixture", "lang": "en"},
            {"id": "royalroad", "name": "Royal Road"}
        ]);
        let normalized = normalize_ids(value);
        let items = normalized.as_array().unwrap();
        assert_eq!(items[0]["id"], serde_json::json!("638504049"));
        assert_eq!(items[1]["id"], serde_json::json!("royalroad"));
    }

    #[test]
    fn normalize_ids_uses_keiyoushi_pkg_as_id() {
        let value = serde_json::json!([
            {"name": "MangaPill", "pkg": "eu.kanade.tachiyomi.en.mangapill", "apk": "https://github.com/keiyoushi/extensions/releases/download/v1.4.x/tachiyomi-en.mangapill-v1.4.x.apk", "lang": "en", "code": 199, "version": "1.4.199", "hasReadme": true, "isNsfw": true},
            {"id": "en.aquamanga", "name": "Aqua Manga"}
        ]);
        let normalized = normalize_ids(value);
        let items = normalized.as_array().unwrap();
        assert_eq!(
            items[0]["id"],
            serde_json::json!("eu.kanade.tachiyomi.en.mangapill")
        );
        assert_eq!(items[0]["lang"], serde_json::json!("en"));
        assert_eq!(items[1]["id"], serde_json::json!("en.aquamanga"));
    }

    #[test]
    fn content_type_prefers_the_entry_field() {
        let mangayomi = SourceListType::Mangayomi;
        let of = |entry| content_type_of(&mangayomi, &entry);
        assert_eq!(of(serde_json::json!({"itemType": 0})), ContentType::Manga);
        assert_eq!(of(serde_json::json!({"itemType": 1})), ContentType::Anime);
        assert_eq!(
            of(serde_json::json!({"itemType": 2, "isManga": false})),
            ContentType::Novel
        );
        assert_eq!(of(serde_json::json!({"itemType": 7})), ContentType::Unknown);
        assert_eq!(of(serde_json::json!({"isManga": true})), ContentType::Manga);
        assert_eq!(
            of(serde_json::json!({"isManga": false})),
            ContentType::Unknown
        );
        assert_eq!(of(serde_json::json!({})), ContentType::Unknown);
    }

    #[test]
    fn content_type_falls_back_to_the_catalog_format() {
        let entry = serde_json::json!({"id": "x"});
        assert_eq!(
            content_type_of(&SourceListType::Aidoku, &entry),
            ContentType::Manga
        );
        assert_eq!(
            content_type_of(&SourceListType::Keiyoushi, &entry),
            ContentType::Manga
        );
        assert_eq!(
            content_type_of(&SourceListType::LnReader, &entry),
            ContentType::Novel
        );
    }

    #[test]
    fn only_certain_nsfw_ratings_count() {
        let nsfw = |list_type, entry| is_certainly_nsfw(&list_type, &entry);
        use SourceListType::*;
        assert!(nsfw(Aidoku, serde_json::json!({"contentRating": 2})));
        assert!(!nsfw(Aidoku, serde_json::json!({"contentRating": 1})));
        assert!(nsfw(Aidoku, serde_json::json!({"nsfw": 2})));
        assert!(!nsfw(Aidoku, serde_json::json!({"nsfw": 1})));
        assert!(nsfw(Keiyoushi, serde_json::json!({"nsfw": 1})));
        assert!(!nsfw(Keiyoushi, serde_json::json!({"nsfw": 0})));
        assert!(nsfw(Keiyoushi, serde_json::json!({"contentWarning": 3})));
        assert!(!nsfw(Keiyoushi, serde_json::json!({"contentWarning": 2})));
        assert!(nsfw(Mangayomi, serde_json::json!({"isNsfw": true})));
        assert!(!nsfw(Mangayomi, serde_json::json!({"isNsfw": false})));
        assert!(!nsfw(LnReader, serde_json::json!({})));
    }

    #[test]
    fn no_source_lists_is_not_an_error() {
        let sources = futures::executor::block_on(list_available_sources(Vec::new())).unwrap();
        assert!(sources.is_empty());
    }

    /// Serves `body` as the response to every request and returns the
    /// address to point a source list at.
    async fn serve_index(body: &'static str) -> std::net::SocketAddr {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        crate::log_context::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                crate::log_context::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let _ = socket.read(&mut buf).await;
                    let response = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        addr
    }

    fn aidoku_list(url: &str) -> SourceList {
        SourceList {
            url: Url::parse(url).unwrap(),
            source_type: SourceListType::Aidoku,
        }
    }

    /// A dead source list must not take the other lists down with it (issue
    /// #2: one 404ing index made the whole available-sources screen fail).
    #[tokio::test]
    async fn skips_broken_source_list_and_keeps_the_working_ones() {
        let addr = serve_index(
            r#"{"sources":[{"id":"en.working","name":"Working","version":1,"downloadURL":"sources/en.working-v1.aix","languages":["en"]}]}"#,
        )
        .await;

        let sources = list_available_sources(vec![
            // Connection refused: the list cannot be fetched at all.
            aidoku_list("http://127.0.0.1:1/index.min.json"),
            aidoku_list(&format!("http://{addr}/index.min.json")),
        ])
        .await
        .expect("a single broken list must not fail the listing");

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].id.value(), "en.working");
    }

    /// HTML instead of an index (a host that 404s to a landing page) is a
    /// parse failure, skipped like any other broken list.
    #[tokio::test]
    async fn skips_source_list_serving_html() {
        let addr = serve_index("<!DOCTYPE html><html><body>404</body></html>").await;

        let error =
            list_available_sources(vec![aidoku_list(&format!("http://{addr}/index.min.json"))])
                .await
                .expect_err("every list failing is still an error");

        assert!(format!("{error:#}").contains("failed to load every configured source list"));
    }
}
