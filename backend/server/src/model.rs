use serde::Serialize;

use shared::{
    chapter_storage::ChapterStorage,
    languages::{self, SourceLanguages},
    model::{
        Chapter as DomainChapter, ContentType, Manga as DomainManga,
        SourceInformation as DomainSourceInformation,
    },
    source::model::MangaViewer,
};

/// Resolves each manga's cover to a local `file://` URL served from the
/// chapter storage's downloaded poster, if one exists -- otherwise leaves the
/// existing (typically remote) `cover_url` as-is, rather than clearing it.
pub fn resolve_manga_covers(mangas: &mut [DomainManga], chapter_storage: &ChapterStorage) {
    for manga in mangas.iter_mut() {
        if let Some(local_cover_url) = chapter_storage
            .poster_exists(&manga.information.id)
            .and_then(|path| path_to_file_url(&path))
        {
            manga.information.cover_url = Some(local_cover_url);
        }
    }
}

/// Converts a local filesystem path into a `file://` URL, falling back to
/// canonicalizing the path first if the direct conversion fails (e.g. for a
/// relative path `Url::from_file_path` can't handle on its own).
pub fn path_to_file_url(path: &std::path::Path) -> Option<url::Url> {
    match url::Url::from_file_path(path) {
        Ok(url) => Some(url),
        Err(_) => match path.canonicalize() {
            Ok(canonical_path) => url::Url::from_file_path(canonical_path).ok(),
            Err(e) => {
                log::warn!("Error canonicalizing path: {}", e);
                None
            }
        },
    }
}

#[derive(Serialize)]
pub struct SourceInformation {
    id: String,
    name: String,
    version: serde_json::Value,
    languages: Vec<String>,
    source_of_source: Option<String>,
}

/// A source of the catalog, with the filter categories its language
/// values sort it into (see `shared::languages::categorize`).
#[derive(Serialize)]
pub struct AvailableSourceInformation {
    #[serde(flatten)]
    information: SourceInformation,
    language_categories: SourceLanguages,
    /// `manga`, `novel` or `unknown`.
    content_type: ContentType,
    /// Whether the catalog marks the source as certainly NSFW.
    nsfw: bool,
}

impl From<DomainSourceInformation> for AvailableSourceInformation {
    fn from(value: DomainSourceInformation) -> Self {
        let language_categories = languages::categorize(&value.languages);
        let content_type = value.content_type;
        let nsfw = value.nsfw;
        Self {
            information: value.into(),
            language_categories,
            content_type,
            nsfw,
        }
    }
}

impl From<DomainSourceInformation> for SourceInformation {
    fn from(value: DomainSourceInformation) -> Self {
        Self {
            id: value.id.value().clone(),
            name: value.name,
            version: value.version,
            languages: value.languages,
            source_of_source: value.source_of_source,
        }
    }
}

#[derive(Serialize)]
pub struct Manga {
    // FIXME maybe both `id` and `source_id` should be encoded into a single field
    // imo it makes more sense from the frontend perspective
    id: String,
    source: SourceInformation,
    title: String,
    unread_chapters_count: Option<usize>,
    last_read: Option<i64>,
    in_library: bool,
    manga_cover: Option<url::Url>,
    viewer: MangaViewer,
    state_viewer: bool,
    /// Only when known (search results), for the relevance order.
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
}

impl From<DomainManga> for Manga {
    fn from(value: DomainManga) -> Self {
        Self {
            id: value.information.id.value().clone(),
            source: value.source_information.into(),
            title: value.information.title.unwrap_or("Unknown title".into()),
            unread_chapters_count: value.unread_chapters_count,
            last_read: value.last_read,
            in_library: value.in_library,
            manga_cover: value.information.cover_url,
            viewer: value.information.viewer,
            state_viewer: value.state_viewer,
            description: value.information.description,
        }
    }
}

#[derive(Serialize)]
pub struct Chapter {
    source_id: String,
    manga_id: String,
    id: String,
    title: String,
    scanlator: Option<String>,
    chapter_num: Option<f32>,
    volume_num: Option<f32>,
    /// The timestamp (in seconds since epoch) of when this chapter was
    /// published by the source, if known.
    last_updated: Option<i64>,
    read: bool,
    last_read: Option<i64>,
    downloaded: bool,
    incomplete: bool,
    locked: bool,
    lang: Option<String>,
    on_tmpfs: bool,
}

impl From<DomainChapter> for Chapter {
    fn from(
        DomainChapter {
            information: chapter_information,
            state,
            downloaded,
            incomplete,
            on_tmpfs,
        }: DomainChapter,
    ) -> Self {
        Self {
            // FIXME what the fuck why
            source_id: chapter_information.id.source_id().value().clone(),
            manga_id: chapter_information.id.manga_id().value().clone(),
            id: chapter_information.id.value().clone(),
            title: chapter_information.title.unwrap_or("Unknown title".into()),
            scanlator: chapter_information.scanlator,
            chapter_num: chapter_information.chapter_number,
            volume_num: chapter_information.volume_number,
            last_updated: chapter_information.last_updated,
            read: state.read,
            last_read: state.last_read,
            downloaded,
            incomplete,
            locked: chapter_information.locked.unwrap_or_default(),
            lang: chapter_information.lang,
            on_tmpfs,
        }
    }
}
