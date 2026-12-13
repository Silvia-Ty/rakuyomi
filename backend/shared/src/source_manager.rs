use crate::log_err::LogErr;
use crate::tracked_mutex::TrackedMutex;
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{bail, Context, Result};

use crate::{
    model::SourceId,
    settings::{Settings, SourceSettingValue},
    source::{Source, SourceBackend},
    source_collection::SourceCollection,
};

/// The file in the sources folder that names the source file of the current
/// preview, so a preview left behind by a crash is removed at the next start.
const PREVIEW_FILE: &str = ".preview";

/// Appended to the files of an installed source while a new version of it is
/// installed (see [`ReplacedFiles`]).
const REPLACED_SUFFIX: &str = ".replaced";

/// The files of an installed source that an install of a new version
/// writes over. They are set aside before the new files are written: put
/// back when the new version fails to load, so the installed version keeps
/// working, and removed once it loaded. A crash in between leaves them set
/// aside; [`SourceManager::from_folder`] puts them back.
struct ReplacedFiles {
    files: Vec<PathBuf>,
}

impl ReplacedFiles {
    fn replaced_path(file: &Path) -> PathBuf {
        let mut name = file.as_os_str().to_owned();
        name.push(REPLACED_SUFFIX);
        PathBuf::from(name)
    }

    /// Sets aside every one of `files` that exists.
    fn set_aside(files: Vec<PathBuf>) -> Result<Self> {
        let replaced = Self { files };
        for file in &replaced.files {
            if file.exists() {
                if let Err(error) = fs::rename(file, Self::replaced_path(file)) {
                    replaced.put_back();
                    return Err(error)
                        .with_context(|| format!("while setting aside {}", file.display()));
                }
            }
        }
        Ok(replaced)
    }

    /// Removes the files written since and puts the set aside ones back.
    fn put_back(&self) {
        for file in &self.files {
            let replaced = Self::replaced_path(file);
            if replaced.exists() {
                fs::rename(&replaced, file).log_err("putting back a replaced source file");
            } else if file.exists() {
                fs::remove_file(file).log_err("removing a source file of a failed install");
            }
        }
    }

    /// Removes the set aside files: the new version is installed.
    fn drop_replaced(&self) {
        for file in &self.files {
            let replaced = Self::replaced_path(file);
            if replaced.exists() {
                fs::remove_file(&replaced).log_err("removing a replaced source file");
            }
        }
    }

    /// Puts back the files a crash during an install left set aside.
    fn restore_interrupted(folder: &Path) -> Result<()> {
        for entry in fs::read_dir(folder)?.flatten() {
            let path = entry.path();
            let Some(original) = path
                .to_str()
                .and_then(|path| path.strip_suffix(REPLACED_SUFFIX))
                .map(PathBuf::from)
            else {
                continue;
            };
            log::warn!(
                "putting back {} after an interrupted install",
                original.display()
            );
            fs::rename(&path, &original)
                .with_context(|| format!("while putting back {}", original.display()))?;
        }
        Ok(())
    }
}

/// A source loaded to be looked at before installing it: its file lies in
/// the sources folder like an installed one, but its sources are left out
/// of [`SourceCollection::sources`] and the file is removed again unless the
/// preview is kept.
#[derive(Clone)]
struct Preview {
    /// The source file of the preview.
    file: PathBuf,
    /// The sources registered from that file.
    ids: Vec<SourceId>,
}

#[derive(Clone)]
pub struct SourceManager {
    sources_folder: PathBuf,
    pub sources_by_id: HashMap<SourceId, Source>,
    pub settings: Settings,
    #[cfg(not(feature = "all"))]
    pub file_sources: HashMap<String, String>,
    preview: Option<Preview>,
}

impl SourceManager {
    pub fn new(
        sources_folder: PathBuf,
        sources_by_id: HashMap<SourceId, Source>,
        settings: Settings,
    ) -> Self {
        Self {
            sources_folder,
            sources_by_id,
            settings,
            #[cfg(not(feature = "all"))]
            file_sources: HashMap::new(),
            preview: None,
        }
    }

    pub fn from_folder(path: PathBuf, settings: Settings) -> Result<Self> {
        fs::create_dir_all(&path).context("while trying to ensure sources folder exists")?;
        // A failure here must not stop the backend from starting.
        ReplacedFiles::restore_interrupted(&path)
            .log_err("putting back the files of an interrupted install");

        Ok(Self {
            sources_folder: path,
            sources_by_id: HashMap::new(),
            settings,
            #[cfg(not(feature = "all"))]
            file_sources: HashMap::new(),
            preview: None,
        })
    }

    /// The installed source file a source id belongs to, if any.
    pub fn installed_file_of(&self, id: &SourceId) -> Option<PathBuf> {
        self.source_file_for_id(id)
    }

    /// Turns the just installed source `id` into a preview and returns the
    /// sources registered from its file. Any earlier preview must have been
    /// discarded first.
    pub fn mark_preview(&mut self, id: &SourceId) -> Result<Vec<SourceId>> {
        let file = self
            .source_file_for_id(id)
            .with_context(|| format!("the preview of '{}' has no source file", id.value()))?;
        let ids: Vec<SourceId> = self
            .sources_by_id
            .keys()
            .filter(|key| self.source_file_for_id(key).as_deref() == Some(file.as_path()))
            .cloned()
            .collect();
        fs::write(
            self.sources_folder.join(PREVIEW_FILE),
            file.to_string_lossy().as_bytes(),
        )
        .context("while writing the preview file")?;
        self.preview = Some(Preview {
            file,
            ids: ids.clone(),
        });

        Ok(ids)
    }

    /// Keeps the preview when `id` belongs to it: its sources count as
    /// installed from now on. Returns whether a preview was kept.
    pub fn keep_preview(&mut self, id: &SourceId) -> bool {
        let belongs = self.preview.as_ref().is_some_and(|preview| {
            preview.ids.contains(id)
                || self.source_file_for_id(id).as_deref() == Some(preview.file.as_path())
        });
        if !belongs {
            return false;
        }
        self.preview = None;
        fs::remove_file(self.sources_folder.join(PREVIEW_FILE)).log_err("removing preview file");
        log::info!("kept the preview of {} as installed source", id.value());

        true
    }

    /// Removes the source of the current preview, if there is one.
    pub fn discard_preview(&mut self) -> Result<()> {
        if let Some(preview) = self.preview.take() {
            self.remove_preview_file(&preview.file)?;
        }

        Ok(())
    }

    /// Removes the source of a preview a crash left behind. Called once
    /// after the sources were loaded at startup.
    pub fn discard_stale_preview(&mut self) -> Result<()> {
        let marker = self.sources_folder.join(PREVIEW_FILE);
        let Ok(file) = fs::read_to_string(&marker) else {
            return Ok(());
        };
        self.remove_preview_file(Path::new(file.trim()))
    }

    /// Uninstalls every source of the preview file `file` and removes the
    /// preview marker.
    fn remove_preview_file(&mut self, file: &Path) -> Result<()> {
        let ids: Vec<SourceId> = self
            .sources_by_id
            .keys()
            .filter(|key| self.source_file_for_id(key).as_deref() == Some(file))
            .cloned()
            .collect();
        for id in &ids {
            self.uninstall_any_source(id)?;
        }
        if file.exists() {
            fs::remove_file(file)?;
        }
        let marker = self.sources_folder.join(PREVIEW_FILE);
        if marker.exists() {
            fs::remove_file(&marker)?;
        }

        Ok(())
    }

    /// Whether `id` is a source of the current preview.
    fn is_preview(&self, id: &SourceId) -> bool {
        self.preview
            .as_ref()
            .is_some_and(|preview| preview.ids.contains(id))
    }

    /// Runs `write_and_load`, which writes the files of a new version of a
    /// source and loads it, with the installed `files` set aside (see
    /// [`ReplacedFiles`]): when it fails, the installed version is put back
    /// as it was, so a failed update never breaks the installed source.
    fn replace_source_files<T>(
        &self,
        files: Vec<PathBuf>,
        write_and_load: impl FnOnce(&Self) -> Result<T>,
    ) -> Result<T> {
        let replaced = ReplacedFiles::set_aside(files)?;
        match write_and_load(self) {
            Ok(value) => {
                replaced.drop_replaced();
                Ok(value)
            }
            Err(error) => {
                replaced.put_back();
                Err(error)
            }
        }
    }

    /// The source file `path` and its meta file.
    fn with_meta_file(path: &Path) -> Vec<PathBuf> {
        let mut files = vec![path.to_path_buf()];
        files.extend(crate::source::BlockingSource::meta_source_path(path).ok());
        files
    }

    pub fn install_source(
        &mut self,
        id: &SourceId,
        contents: impl AsRef<[u8]>,
        source_of_source: String,
        arc_manager: &Arc<TrackedMutex<SourceManager>>,
    ) -> Result<()> {
        let target_path = self.source_path(id);
        let source = self.replace_source_files(Self::with_meta_file(&target_path), |manager| {
            fs::write(&target_path, contents)?;
            Source::write_meta_file(&target_path, source_of_source, None)?;
            Source::from_aix_file(&target_path, manager, arc_manager)
        })?;
        self.sources_by_id.insert(id.clone(), source);
        #[cfg(not(feature = "all"))]
        self.file_sources.insert(
            id.value().to_owned(),
            target_path.to_string_lossy().to_string(),
        );

        Ok(())
    }

    /// Installs an LNReader plugin: the raw JS is stored as `<id>.lnreader.js`.
    pub fn install_lnreader_source(
        &mut self,
        id: &SourceId,
        contents: impl AsRef<[u8]>,
        source_of_source: String,
        languages: Option<Vec<String>>,
        arc_manager: &Arc<TrackedMutex<SourceManager>>,
    ) -> Result<()> {
        let target_path = self.lnreader_source_path(id);
        let mut files = Self::with_meta_file(&target_path);
        files.push(self.lnreader_probe_path(id));
        let source = self.replace_source_files(files, |manager| {
            fs::write(&target_path, contents)?;
            Source::write_meta_file(&target_path, source_of_source, languages)?;
            let source = Source::from_lnreader_file(&target_path, manager, arc_manager)?;
            // Installing is an explicit user action with the network up, so
            // the probe runs right away: it writes the probe cache (later
            // loads read it and skip the JS evaluation) and the source is
            // fully probed from the start, showing its real manifest in the
            // installed-sources list.
            source
                .probe()
                .with_context(|| format!("failed to probe LNReader plugin {}", id.value()))?;
            Ok(source)
        })?;
        self.sources_by_id.insert(id.clone(), source);
        #[cfg(not(feature = "all"))]
        self.file_sources.insert(
            id.value().to_owned(),
            target_path.to_string_lossy().to_string(),
        );

        Ok(())
    }

    /// The installed LNReader sources without a language, each with the
    /// source list it was installed from.
    pub fn lnreader_sources_without_language(&self) -> HashMap<String, String> {
        self.sources_by_id
            .iter()
            .filter_map(|(id, source)| {
                let manifest = source.manifest();
                if manifest.info.languages.is_some() || manifest.info.lang.is_some() {
                    return None;
                }
                let from = manifest.source_of_source?;
                self.lnreader_source_path(id)
                    .exists()
                    .then(|| (id.value().clone(), from))
            })
            .collect()
    }

    /// Stores the languages of an installed LNReader source and loads it
    /// again. A source removed in the meantime is left alone.
    pub fn set_lnreader_languages(
        &mut self,
        id: &SourceId,
        languages: Vec<String>,
        arc_manager: &Arc<TrackedMutex<SourceManager>>,
    ) -> Result<()> {
        let path = self.lnreader_source_path(id);
        let from = self
            .sources_by_id
            .get(id)
            .and_then(|source| source.manifest().source_of_source);
        let Some(from) = from.filter(|_| path.exists()) else {
            return Ok(());
        };
        Source::write_meta_file(&path, from, Some(languages))?;
        let source = Source::from_lnreader_file(&path, self, arc_manager)?;
        self.sources_by_id.insert(id.clone(), source);
        Ok(())
    }

    /// Installs a MangaYomi extension: the code is stored as
    /// `<id>.mangayomi.dart` or `<id>.mangayomi.js` (per the
    /// `sourceCodeLanguage` field of the index entry: `0` Dart, `1`
    /// JavaScript) with its `index.json` entry as a `<id>.mangayomi.json`
    /// sidecar. Anime extensions (`itemType: 1`) are rejected.
    pub fn install_mangayomi_source(
        &mut self,
        id: &SourceId,
        code: impl AsRef<[u8]>,
        metadata: impl AsRef<[u8]>,
        source_of_source: String,
        arc_manager: &Arc<TrackedMutex<SourceManager>>,
    ) -> Result<()> {
        let metadata: serde_json::Value =
            serde_json::from_slice(metadata.as_ref()).context("invalid extension metadata JSON")?;
        if metadata
            .get("itemType")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
            == 1
        {
            bail!(
                "MangaYomi anime extension '{}' is not supported",
                id.value()
            );
        }
        // The stored metadata must carry its own `id`; `from_mangayomi_file`
        // rejects metadata without one. The install pipelines that lose the
        // key (e.g. `#[serde(flatten)]` in `install_source`) restore it before
        // calling this.
        let metadata: serde_json::Value = match metadata.get("id") {
            Some(_) => metadata,
            None => bail!(
                "MangaYomi extension metadata for '{}' is missing its `id`",
                id.value()
            ),
        };
        let is_js = metadata
            .get("sourceCodeLanguage")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
            == 1;
        let target_path = if is_js {
            self.mangayomi_js_source_path(id)
        } else {
            self.mangayomi_source_path(id)
        };
        let mut files = Self::with_meta_file(&target_path);
        files.push(target_path.with_extension("json"));
        files.push(self.mangayomi_probe_path(id));
        let source = self.replace_source_files(files, |manager| {
            fs::write(&target_path, code)?;
            fs::write(target_path.with_extension("json"), metadata.to_string())?;
            Source::write_meta_file(&target_path, source_of_source, None)?;
            let source = Source::from_mangayomi_file(&target_path, manager, arc_manager)?;
            // See `install_lnreader_source`: the probe runs eagerly so the
            // probe cache is written and the source is fully probed from the
            // start.
            source
                .probe()
                .with_context(|| format!("failed to probe MangaYomi extension {}", id.value()))?;
            Ok(source)
        })?;
        self.sources_by_id.insert(id.clone(), source);
        #[cfg(not(feature = "all"))]
        self.file_sources.insert(
            id.value().to_owned(),
            target_path.to_string_lossy().to_string(),
        );

        Ok(())
    }

    /// Installs a keiyoushi extension APK: the bytes are stored as
    /// `<pkg>.keiyoushi.apk` (one per extension package), and every source
    /// bundled in the APK is registered individually (see
    /// [`Source::from_keiyoushi_file`]). For a multi-source APK,
    /// `languages` restricts which bundled sources are registered; the
    /// selection is stored in the meta file so reloads keep it.
    pub fn install_keiyoushi_source(
        &mut self,
        id: &SourceId,
        contents: impl AsRef<[u8]>,
        source_of_source: String,
        arc_manager: &Arc<TrackedMutex<SourceManager>>,
        languages: Option<&[String]>,
    ) -> Result<()> {
        if languages.is_some_and(|langs| langs.is_empty()) {
            bail!("keiyoushi language selection is empty");
        }

        let target_path = self.keiyoushi_source_path(id);
        let mut files = Self::with_meta_file(&target_path);
        files.push(self.keiyoushi_probe_path(id));
        let sources = self.replace_source_files(files, |manager| {
            fs::write(&target_path, contents)?;
            Source::write_meta_file(
                &target_path,
                source_of_source,
                languages.map(|l| l.to_vec()),
            )?;
            Source::from_keiyoushi_file(&target_path, manager, arc_manager)
        })?;

        // The selection in the meta file replaces any previous one, so drop
        // the sources previously registered from this APK first; otherwise
        // the registered set would mix the old and the new selection.
        let doomed: Vec<SourceId> = self
            .sources_by_id
            .iter()
            .filter_map(|(id, source)| match &source.backend {
                SourceBackend::Keiyoushi(keiyoushi) => {
                    (keiyoushi.apk_path() == target_path).then(|| id.clone())
                }
                _ => None,
            })
            .collect();
        for doomed_id in doomed {
            self.sources_by_id.remove(&doomed_id);
            #[cfg(not(feature = "all"))]
            self.file_sources.remove(doomed_id.value());
        }

        for source in sources {
            let source_id = SourceId::new(source.manifest().info.id.clone());
            #[cfg(not(feature = "all"))]
            self.file_sources.insert(
                source_id.value().to_owned(),
                target_path.to_string_lossy().to_string(),
            );
            self.sources_by_id.insert(source_id, source);
        }

        Ok(())
    }

    pub fn uninstall_source(&mut self, id: &SourceId) -> Result<()> {
        let source_path = self.source_path(id);
        fs::remove_file(&source_path)?;

        self.sources_by_id.remove(&id.clone());
        #[cfg(not(feature = "all"))]
        self.file_sources.remove(id.value());

        Ok(())
    }

    /// Removes a WASM, an LNReader, a MangaYomi and a Keiyoushi source file
    /// if present. Keiyoushi sources of the same APK share one file, so the
    /// removal clears every registered source of that extension.
    pub fn uninstall_any_source(&mut self, id: &SourceId) -> Result<()> {
        let mut removed = Vec::new();
        for path in [
            self.source_path(id),
            self.lnreader_source_path(id),
            self.lnreader_probe_path(id),
            self.mangayomi_source_path(id),
            self.mangayomi_js_source_path(id),
            self.mangayomi_probe_path(id),
            self.keiyoushi_source_path(id),
            self.keiyoushi_probe_path(id),
        ] {
            if path.exists() {
                fs::remove_file(&path)?;
                removed.push(path.clone());
            }
            let meta_path = path.with_extension("json");
            if meta_path.exists() {
                fs::remove_file(&meta_path)?;
            }
            if let Ok(meta_path) = crate::source::BlockingSource::meta_source_path(&path) {
                if meta_path.exists() {
                    fs::remove_file(&meta_path)?;
                }
            }
        }
        let removed: std::collections::HashSet<std::path::PathBuf> = removed.into_iter().collect();
        // An APK/JS container can register several sources under one file
        // (keiyoushi multiple extensions): every registered source whose
        // file was removed is dropped together with the requested one, so
        // the list never keeps dangling sources. The requested source goes in
        // any case, also when it has no file left.
        let doomed: Vec<SourceId> = self
            .sources_by_id
            .keys()
            .filter(|id2| {
                if *id2 == id {
                    return true;
                }
                let candidates = [
                    self.source_path(id2),
                    self.lnreader_source_path(id2),
                    self.mangayomi_source_path(id2),
                    self.mangayomi_js_source_path(id2),
                    self.keiyoushi_source_path(id2),
                ];
                candidates.iter().any(|p| removed.contains(p))
            })
            .cloned()
            .collect();
        for d in doomed {
            self.sources_by_id.remove(&d);
            #[cfg(not(feature = "all"))]
            self.file_sources.remove(d.value());
        }
        Ok(())
    }

    pub fn update_settings(
        &mut self,
        settings: Settings,
        manager: &Arc<TrackedMutex<SourceManager>>,
    ) -> Result<()> {
        // Only the per-source stored settings affect the loaded sources;
        // global settings (source lists, languages, ...) must not tear down
        // every extension. Reload just the files backing the sources whose
        // settings changed, instead of re-scanning and re-probing the whole
        // collection.
        let changed = self.changed_source_ids(&settings);
        self.settings = settings;
        if changed.is_empty() {
            return Ok(());
        }

        // Several sources may share one file (a keiyoushi APK registers one
        // source per bundled `Source`), so dedupe the affected files.
        let mut files = BTreeSet::new();
        for id in &changed {
            if let Some(path) = self.source_file_for_id(id) {
                files.insert(path);
            }
        }
        for path in files {
            self.reload_source_file(&path, manager)?;
        }

        Ok(())
    }

    /// The ids of the sources whose stored settings differ between the
    /// current settings and the given one.
    fn changed_source_ids(&self, settings: &Settings) -> Vec<SourceId> {
        let old = &self.settings.source_settings;
        let new = &settings.source_settings;
        let mut keys: Vec<&String> = old.keys().collect();
        keys.extend(new.keys());
        keys.sort();
        keys.dedup();
        keys.into_iter()
            .filter(|key| old.get(*key) != new.get(*key))
            .map(|key| SourceId::new(key.clone()))
            .collect()
    }

    /// The on-disk file a registered source was loaded from, if any.
    fn source_file_for_id(&self, id: &SourceId) -> Option<PathBuf> {
        #[cfg(not(feature = "all"))]
        if let Some(path) = self.file_sources.get(id.value()) {
            return Some(PathBuf::from(path));
        }
        let candidates = match self.sources_by_id.get(id).map(|source| &source.backend) {
            Some(SourceBackend::Keiyoushi(keiyoushi)) => {
                vec![keiyoushi.apk_path().to_path_buf()]
            }
            _ => vec![],
        };
        candidates
            .into_iter()
            .chain([
                self.source_path(id),
                self.lnreader_source_path(id),
                self.mangayomi_source_path(id),
                self.mangayomi_js_source_path(id),
                self.keiyoushi_source_path(id),
            ])
            .find(|path| path.exists())
    }

    /// Drop every source registered from `path`, then re-register them from
    /// the file. Re-running the loader picks up the freshly saved stored
    /// settings, and dropping the old sources tears down their worker
    /// engines so the next call boots with the new values.
    fn reload_source_file(
        &mut self,
        path: &Path,
        manager: &Arc<TrackedMutex<SourceManager>>,
    ) -> Result<()> {
        let doomed: Vec<SourceId> = self
            .sources_by_id
            .keys()
            .filter(|id| self.source_file_for_id(id).as_deref() == Some(path))
            .cloned()
            .collect();
        for id in &doomed {
            self.sources_by_id.remove(id);
            #[cfg(not(feature = "all"))]
            self.file_sources.remove(id.value());
        }

        let name = path.file_name().map(|n| n.to_string_lossy().to_string());
        let is_keiyoushi = name
            .as_deref()
            .is_some_and(|name| name.ends_with(crate::source::keiyoushi::KEIYOUSHI_FILE_SUFFIX));
        let is_lnreader = name
            .as_deref()
            .is_some_and(|name| name.ends_with(crate::source::lnreader::LNREADER_FILE_SUFFIX));
        let is_mangayomi = name.as_deref().is_some_and(|name| {
            name.ends_with(crate::source::mangayomi::MANGA_YOMI_FILE_SUFFIX)
                || name.ends_with(crate::source::mangayomi::MANGA_YOMI_JS_FILE_SUFFIX)
        });

        let sources = if is_keiyoushi {
            Source::from_keiyoushi_file(path, self, manager)?
        } else if is_lnreader {
            vec![Source::from_lnreader_file(path, self, manager)?]
        } else if is_mangayomi {
            vec![Source::from_mangayomi_file(path, self, manager)?]
        } else {
            vec![Source::from_aix_file(path, self, manager)?]
        };

        for source in sources {
            let id = source.manifest().info.id.clone();
            #[cfg(not(feature = "all"))]
            self.file_sources
                .insert(id.clone(), path.to_string_lossy().to_string());
            self.sources_by_id.insert(SourceId::new(id.clone()), source);
        }

        Ok(())
    }

    pub fn update_source_setting(
        &mut self,
        source_id: String,
        snapshot: HashMap<String, SourceSettingValue>,
        arc_manager: &Arc<TrackedMutex<SourceManager>>,
    ) -> Result<()> {
        let mut settings = self.settings.clone();
        settings.source_settings.insert(source_id, snapshot);

        self.settings = settings;
        self.sources_by_id = self.load_all_sources(arc_manager)?;

        Ok(())
    }

    /// Loads every source file in the sources folder.
    ///
    /// A source file that cannot be loaded (truncated download, corrupted
    /// archive, unsupported runtime version, ...) is skipped and logged
    /// instead of failing the whole load: one broken file used to abort the
    /// backend at startup, which the plugin then answered by restarting the
    /// backend in a loop until KOReader itself went down. Callers get every
    /// source that could be loaded.
    pub fn load_all_sources(
        &mut self,
        manager: &Arc<TrackedMutex<SourceManager>>,
    ) -> Result<HashMap<SourceId, Source>> {
        let files = fs::read_dir(&self.sources_folder).with_context(|| {
            format!(
                "while attempting to read source collection at {}",
                self.sources_folder.display()
            )
        })?;

        #[cfg(not(feature = "all"))]
        self.file_sources.clear();

        let mut sources_by_id = HashMap::new();
        for entry in files.flatten() {
            let path = entry.path();

            let sources = match self.load_source_file(&path, manager) {
                Ok(sources) => sources,
                Err(error) => {
                    log::warn!("skipping broken source file {}: {error:#}", path.display());
                    continue;
                }
            };

            for source in sources {
                #[cfg(not(feature = "all"))]
                self.file_sources.insert(
                    source.manifest().info.id.clone(),
                    path.as_path().to_string_lossy().to_string(),
                );

                sources_by_id.insert(SourceId::new(source.manifest().info.id.clone()), source);
            }
        }

        Ok(sources_by_id)
    }

    /// Loads one source file, dispatching on its extension. Returns an empty
    /// list for files that are not sources at all.
    fn load_source_file(
        &self,
        path: &Path,
        manager: &Arc<TrackedMutex<SourceManager>>,
    ) -> Result<Vec<Source>> {
        let is_lnreader = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("js"))
            && path.file_name().is_some_and(|name| {
                name.to_string_lossy()
                    .ends_with(crate::source::lnreader::LNREADER_FILE_SUFFIX)
            });
        let is_mangayomi = path.file_name().is_some_and(|name| {
            let ext = name.to_string_lossy();
            ext.ends_with(crate::source::mangayomi::MANGA_YOMI_FILE_SUFFIX)
                || ext.ends_with(crate::source::mangayomi::MANGA_YOMI_JS_FILE_SUFFIX)
        });
        let is_keiyoushi = path.file_name().is_some_and(|name| {
            name.to_string_lossy()
                .ends_with(crate::source::keiyoushi::KEIYOUSHI_FILE_SUFFIX)
        });

        if is_keiyoushi {
            // A keiyoushi APK registers one source per bundled `Source`;
            // every one of them maps back to this file on disk.
            return Source::from_keiyoushi_file(path, self, manager);
        }
        if is_lnreader {
            return Ok(vec![Source::from_lnreader_file(path, self, manager)?]);
        }
        if is_mangayomi {
            return Ok(vec![Source::from_mangayomi_file(path, self, manager)?]);
        }
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("aix"))
        {
            return Ok(Vec::new());
        }

        Ok(vec![Source::from_aix_file(path, self, manager)?])
    }

    pub fn source_path(&self, id: &SourceId) -> PathBuf {
        self.sources_folder.join(format!("{}.aix", id.value()))
    }

    pub fn lnreader_source_path(&self, id: &SourceId) -> PathBuf {
        self.sources_folder.join(format!(
            "{}{}",
            id.value(),
            crate::source::lnreader::LNREADER_FILE_SUFFIX
        ))
    }

    /// The path of the probe cache sidecar of an LNReader plugin.
    pub fn lnreader_probe_path(&self, id: &SourceId) -> PathBuf {
        self.sources_folder.join(format!(
            "{}{}",
            id.value(),
            crate::source::lnreader::LNREADER_PROBE_SUFFIX
        ))
    }

    pub fn mangayomi_source_path(&self, id: &SourceId) -> PathBuf {
        self.sources_folder.join(format!(
            "{}{}",
            id.value(),
            crate::source::mangayomi::MANGA_YOMI_FILE_SUFFIX
        ))
    }

    pub fn mangayomi_js_source_path(&self, id: &SourceId) -> PathBuf {
        self.sources_folder.join(format!(
            "{}{}",
            id.value(),
            crate::source::mangayomi::MANGA_YOMI_JS_FILE_SUFFIX
        ))
    }

    /// The path of the probe cache sidecar of a MangaYomi extension.
    pub fn mangayomi_probe_path(&self, id: &SourceId) -> PathBuf {
        self.sources_folder.join(format!(
            "{}{}",
            id.value(),
            crate::source::mangayomi::MANGA_YOMI_PROBE_SUFFIX
        ))
    }

    /// The path of the keiyoushi extension APK of a source id. Multi-source
    /// APKs register their sources as `<pkg>:<lang>`; they all share the
    /// `<pkg>.keiyoushi.apk` file.
    pub fn keiyoushi_source_path(&self, id: &SourceId) -> PathBuf {
        let pkg = id.value().split(':').next().unwrap_or(id.value());
        self.sources_folder.join(format!(
            "{pkg}{}",
            crate::source::keiyoushi::KEIYOUSHI_FILE_SUFFIX
        ))
    }

    /// The path of the probe cache sidecar of a keiyoushi extension APK
    /// (one per extension package).
    pub fn keiyoushi_probe_path(&self, id: &SourceId) -> PathBuf {
        let pkg = id.value().split(':').next().unwrap_or(id.value());
        self.sources_folder.join(format!(
            "{pkg}{}",
            crate::source::keiyoushi::KEIYOUSHI_PROBE_SUFFIX
        ))
    }
}

impl SourceCollection for SourceManager {
    fn get_by_id(&self, id: &SourceId) -> Option<&Source> {
        self.sources_by_id.get(id)
    }

    /// Every installed source; the sources of a preview are not installed
    /// and only reachable by id.
    fn sources(&self) -> Vec<&Source> {
        self.sources_by_id
            .iter()
            .filter(|(id, _)| !self.is_preview(id))
            .map(|(_, source)| source)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::SourceSettingValue;
    use std::io::Write;

    /// A minimal `.aix` archive: `from_aix_file` only reads these two entries,
    /// and the WASM engine is booted lazily so no `main.wasm` is needed.
    fn write_minimal_aix(path: &Path) {
        let file = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("Payload/source.json", options).unwrap();
        zip.write_all(
            br#"{"info":{"id":"en.test","name":"Test","version":"1.0.0"},"config":null}"#,
        )
        .unwrap();
        zip.start_file("Payload/settings.json", options).unwrap();
        zip.write_all(
            br#"[{"type":"switch","key":"hideWatermark","title":"Hide Watermark","default":false}]"#,
        )
        .unwrap();
        zip.finish().unwrap();
    }

    /// A broken source file must not abort the load of the healthy ones.
    ///
    /// `load_all_sources` runs during backend startup: returning `Err` here
    /// killed the backend, which the plugin then restarted in a loop until
    /// KOReader itself crashed. A corrupted / truncated source file now only
    /// removes that one source.
    #[test]
    fn load_all_sources_skips_broken_files() {
        let directory = tempfile::tempdir().unwrap();
        write_minimal_aix(&directory.path().join("en.test.aix"));
        // A truncated / corrupted archive, e.g. an interrupted download.
        std::fs::write(directory.path().join("broken.aix"), b"not a zip archive").unwrap();

        let arc = std::sync::Arc::new(TrackedMutex::new(
            "source_manager",
            SourceManager::from_folder(directory.path().to_path_buf(), Settings::default())
                .unwrap(),
        ));
        let mut manager =
            SourceManager::from_folder(directory.path().to_path_buf(), Settings::default())
                .unwrap();

        let sources = manager
            .load_all_sources(&arc)
            .expect("broken source files must be skipped, not fatal");

        assert!(
            sources.contains_key(&SourceId::new("en.test".to_string())),
            "the healthy source should still be loaded"
        );
        assert_eq!(sources.len(), 1);
    }

    /// Loads the fixture source of `directory` into a fresh manager.
    fn manager_with_fixture(directory: &Path) -> (SourceManager, Arc<TrackedMutex<SourceManager>>) {
        write_minimal_aix(&directory.join("en.test.aix"));
        let arc = Arc::new(TrackedMutex::new(
            "source_manager",
            SourceManager::from_folder(directory.to_path_buf(), Settings::default()).unwrap(),
        ));
        let mut manager =
            SourceManager::from_folder(directory.to_path_buf(), Settings::default()).unwrap();
        manager.sources_by_id = manager.load_all_sources(&arc).unwrap();
        (manager, arc)
    }

    /// Sources installed without a language get it written to their meta
    /// file and show it right away.
    #[test]
    fn lnreader_languages_are_completed_and_kept() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("atsumaru.lnreader.js");
        std::fs::write(&path, b"module.exports = {};").unwrap();
        Source::write_meta_file(&path, "owner/repo".to_string(), None).unwrap();
        let arc = Arc::new(TrackedMutex::new(
            "source_manager",
            SourceManager::from_folder(directory.path().to_path_buf(), Settings::default())
                .unwrap(),
        ));
        let mut manager =
            SourceManager::from_folder(directory.path().to_path_buf(), Settings::default())
                .unwrap();
        manager.sources_by_id = manager.load_all_sources(&arc).unwrap();
        let id = SourceId::new("atsumaru".to_string());
        assert_eq!(
            manager.lnreader_sources_without_language(),
            HashMap::from([("atsumaru".to_string(), "owner/repo".to_string())])
        );

        manager
            .set_lnreader_languages(&id, vec!["en".to_string()], &arc)
            .unwrap();

        assert!(manager.lnreader_sources_without_language().is_empty());
        let reloaded = manager.load_all_sources(&arc).unwrap();
        let manifest = reloaded[&id].manifest();
        assert_eq!(manifest.info.languages, Some(vec!["en".to_string()]));
        assert_eq!(manifest.source_of_source.as_deref(), Some("owner/repo"));
    }

    /// A preview is reachable by id but not installed; discarding it
    /// removes its file, keeping it makes it an installed source.
    #[test]
    fn preview_is_hidden_until_kept_and_removed_when_discarded() {
        let directory = tempfile::tempdir().unwrap();
        let id = SourceId::new("en.test".to_string());
        let (mut manager, _arc) = manager_with_fixture(directory.path());

        assert_eq!(manager.mark_preview(&id).unwrap(), vec![id.clone()]);
        assert!(manager.sources().is_empty(), "a preview is not installed");
        assert!(
            manager.get_by_id(&id).is_some(),
            "a preview is reachable by id"
        );

        assert!(!manager.keep_preview(&SourceId::new("en.other".to_string())));
        manager.discard_preview().unwrap();
        assert!(manager.get_by_id(&id).is_none());
        assert!(!directory.path().join("en.test.aix").exists());
        assert!(!directory.path().join(PREVIEW_FILE).exists());

        let (mut manager, _arc) = manager_with_fixture(directory.path());
        manager.mark_preview(&id).unwrap();
        assert!(manager.keep_preview(&id));
        manager.discard_preview().unwrap();
        assert_eq!(manager.sources().len(), 1, "a kept preview stays installed");
        assert!(directory.path().join("en.test.aix").exists());
        assert!(!directory.path().join(PREVIEW_FILE).exists());
    }

    /// A preview left behind by a crash is removed at the next start.
    #[test]
    fn stale_preview_is_removed_at_startup() {
        let directory = tempfile::tempdir().unwrap();
        let id = SourceId::new("en.test".to_string());
        let (mut manager, _arc) = manager_with_fixture(directory.path());
        manager.mark_preview(&id).unwrap();
        drop(manager);

        let arc = Arc::new(TrackedMutex::new(
            "source_manager",
            SourceManager::from_folder(directory.path().to_path_buf(), Settings::default())
                .unwrap(),
        ));
        let mut restarted =
            SourceManager::from_folder(directory.path().to_path_buf(), Settings::default())
                .unwrap();
        restarted.sources_by_id = restarted.load_all_sources(&arc).unwrap();
        restarted.discard_stale_preview().unwrap();

        assert!(restarted.get_by_id(&id).is_none());
        assert!(!directory.path().join("en.test.aix").exists());
        assert!(!directory.path().join(PREVIEW_FILE).exists());
    }

    /// No file of the source folder is set aside.
    fn assert_nothing_set_aside(directory: &Path) {
        let set_aside: Vec<_> = std::fs::read_dir(directory)
            .unwrap()
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .ends_with(REPLACED_SUFFIX)
            })
            .collect();
        assert!(set_aside.is_empty(), "left set aside: {set_aside:?}");
    }

    /// An update that fails to load leaves the installed version as it was:
    /// its file on disk and its registration.
    #[test]
    fn failed_update_keeps_the_installed_version() {
        let directory = tempfile::tempdir().unwrap();
        let id = SourceId::new("en.test".to_string());
        let (mut manager, arc) = manager_with_fixture(directory.path());
        let file = directory.path().join("en.test.aix");
        let installed = std::fs::read(&file).unwrap();

        let result = manager.install_source(&id, b"not a zip archive", "list".to_string(), &arc);

        assert!(result.is_err(), "a broken update must fail");
        assert_eq!(std::fs::read(&file).unwrap(), installed);
        assert!(
            manager.get_by_id(&id).is_some(),
            "the installed version stays"
        );
        assert_nothing_set_aside(directory.path());
    }

    /// A source whose file is gone is still removed by an uninstall.
    #[test]
    fn uninstall_removes_a_source_without_file() {
        let directory = tempfile::tempdir().unwrap();
        let id = SourceId::new("en.test".to_string());
        let (mut manager, _arc) = manager_with_fixture(directory.path());
        std::fs::remove_file(directory.path().join("en.test.aix")).unwrap();

        manager.uninstall_any_source(&id).unwrap();

        assert!(manager.get_by_id(&id).is_none());
    }

    /// Files an install set aside before a crash are put back at startup,
    /// over the unfinished new version.
    #[test]
    fn interrupted_install_is_put_back_at_startup() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("en.test.aix");
        write_minimal_aix(&file);
        let installed = std::fs::read(&file).unwrap();
        std::fs::rename(&file, ReplacedFiles::replaced_path(&file)).unwrap();
        std::fs::write(&file, b"unfinished new version").unwrap();

        SourceManager::from_folder(directory.path().to_path_buf(), Settings::default()).unwrap();

        assert_eq!(std::fs::read(&file).unwrap(), installed);
        assert_nothing_set_aside(directory.path());
    }

    /// A settings change must replace the live source.
    ///
    /// `update_settings` reloads only the files whose source changed, so if
    /// `source_file_for_id` cannot resolve an `.aix` under the `all` feature the
    /// reload set is empty and the already-booted source keeps serving the
    /// settings it snapshotted at boot. The WASM engine only refreshes those
    /// settings on a fresh instance, so identity of the `Arc` is the boundary
    /// where the bug lives.
    #[test]
    fn hot_update_replaces_the_live_aidoku_source() {
        let directory = tempfile::tempdir().unwrap();
        let id = SourceId::new("en.test".to_string());
        write_minimal_aix(&directory.path().join("en.test.aix"));

        let arc = std::sync::Arc::new(TrackedMutex::new(
            "source_manager",
            SourceManager::from_folder(directory.path().to_path_buf(), Settings::default())
                .unwrap(),
        ));
        let mut manager =
            SourceManager::from_folder(directory.path().to_path_buf(), Settings::default())
                .unwrap();
        manager.sources_by_id = manager.load_all_sources(&arc).unwrap();
        assert!(
            manager.sources_by_id.contains_key(&id),
            "the fixture source should have been loaded"
        );

        let before = match &manager.sources_by_id[&id].backend {
            SourceBackend::Aidoku(source) => source.clone(),
            _ => panic!("expected an aidoku source"),
        };

        // Simulate POST /installed-sources/en.test/stored-settings.
        let mut next = manager.settings.clone();
        next.source_settings.insert(
            "en.test".to_string(),
            HashMap::from([("hideWatermark".to_string(), SourceSettingValue::Bool(true))]),
        );
        manager.update_settings(next, &arc).unwrap();

        let after = match &manager.sources_by_id[&id].backend {
            SourceBackend::Aidoku(source) => source.clone(),
            _ => panic!("expected an aidoku source"),
        };
        assert!(
            !std::sync::Arc::ptr_eq(&before, &after),
            "update_settings must replace the live source so it re-reads its settings"
        );
        // Replacement alone is not enough: the fresh instance must carry the
        // updated stored value (the engine is never booted here, so the
        // load-time snapshot is still in place to inspect).
        let stored = after
            .lock()
            .unwrap()
            .source_settings
            .as_ref()
            .and_then(|settings| settings.get(&"hideWatermark".to_string()));
        assert_eq!(
            stored,
            Some(SourceSettingValue::Bool(true)),
            "reloaded source must read the updated stored setting"
        );
    }
}
