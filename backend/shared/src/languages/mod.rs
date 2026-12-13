//! Maps the language values source lists publish (codes, names in any
//! spelling, a few country codes) onto one fixed set of languages.
//!
//! Nothing is guessed: a value is cleaned ([`clean`]), split at a fixed set
//! of separators and every part is looked up *exactly* in a table generated
//! from Unicode CLDR (`table.json`, see `scripts/generate-language-table.py`).
//! What the table does not know is reported as unknown.
//!
//! The table keys are cleaned with the same [`clean`] function the lookup
//! uses, so table and runtime can never disagree on spelling.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;

/// Values meaning "several languages, without saying which".
const MULTIPLE_MARKERS: &[&str] = &["all", "multi", "mul", "multisrc"];
/// Values explicitly meaning "some other language".
const UNKNOWN_MARKERS: &[&str] = &["other"];
/// Characters a single value is split at (`中文, 汉语, 漢語`). `/` is not
/// one of them: `pt/br` would become Portuguese and Breton.
const SEPARATORS: &[char] = &[',', '，', '、', ';'];
/// Language codes that are also a common country code. The language wins;
/// the check report flags them so each can be decided on its own.
pub const COLLISION_CODES: &[&str] = &["br", "kr", "se", "ca", "la", "my", "si", "be", "ch", "tw"];

/// A language of the table.
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct Language {
    /// CLDR code, e.g. `de`, `es-419`, `zh-Hant`.
    pub code: String,
    /// Base language of a script or region variant (`zh` for `zh-Hant`).
    pub base: Option<String>,
    /// English name.
    pub en: String,
    /// German name.
    pub de: Option<String>,
    /// Name in the language itself.
    pub native: Option<String>,
    /// Three-letter and deprecated ISO 639 codes (`deu`, `ger`).
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Country variants folded into this language (`pt-BR`, `nl-BE`).
    #[serde(default)]
    pub variants: Vec<String>,
    /// CLDR names of those country variants (`Brazilian Portuguese`).
    #[serde(default)]
    pub variant_names: Vec<String>,
}

#[derive(Deserialize)]
struct TableFile {
    countries: HashMap<String, String>,
    extras: HashMap<String, String>,
    territories: Vec<String>,
    languages: Vec<Language>,
}

/// How a key got into the lookup. Lower variants win over higher ones
/// when two kinds of entry share a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    Marker,
    /// A fixed mapping from the extras list of the table.
    Extra,
    Code,
    Alias,
    Country,
    Name,
    /// Not a key: `<language>-<country>` folded into the language.
    CountryVariant,
}

/// What a single key stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Language(String),
    Multiple,
    Unknown,
}

#[derive(Debug, Clone)]
struct Key {
    target: Target,
    origin: Origin,
    /// Two different languages claim this key with the same origin, so it
    /// is not used (resolves to unknown).
    ambiguous: bool,
    /// A weaker entry for another target lost against this one.
    shadowed: Vec<(Origin, Target)>,
}

struct Table {
    languages: Vec<Language>,
    by_code: HashMap<String, usize>,
    keys: HashMap<String, Key>,
    /// Lowercased ISO 3166 country codes.
    territories: HashSet<String>,
}

/// Cleans a language value: removes invisible formatting characters, turns
/// no-break spaces into spaces, trims and collapses whitespace, normalises
/// to NFC, lowercases (Unicode-aware) and turns `_` into `-`. Subtags like
/// `-br` are kept here; see [`resolve`] for country subtags.
pub fn clean(value: &str) -> String {
    let visible: String = value
        .chars()
        .filter(|c| {
            !matches!(
                *c,
                '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
                    | '\u{FEFF}'
                    | '\u{00AD}'
            )
        })
        .map(|c| if c == '\u{00A0}' { ' ' } else { c })
        .collect();

    visible
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .nfc()
        .collect::<String>()
        .to_lowercase()
        .replace('_', "-")
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let file: TableFile = serde_json::from_str(include_str!("table.json"))
            .expect("languages/table.json is valid");
        build_table(file)
    })
}

fn build_table(file: TableFile) -> Table {
    let mut keys: HashMap<String, Key> = HashMap::new();
    let mut add = |raw: &str, target: Target, origin: Origin| {
        let key = clean(raw);
        if key.is_empty() {
            return;
        }
        match keys.get_mut(&key) {
            None => {
                keys.insert(
                    key,
                    Key {
                        target,
                        origin,
                        ambiguous: false,
                        shadowed: Vec::new(),
                    },
                );
            }
            Some(existing) if existing.target == target => {
                existing.origin = existing.origin.min(origin);
            }
            Some(existing) if origin < existing.origin => {
                let lost = (existing.origin, existing.target.clone());
                existing.shadowed.push(lost);
                existing.target = target;
                existing.origin = origin;
                existing.ambiguous = false;
            }
            Some(existing) if origin == existing.origin => {
                existing.ambiguous = true;
                existing.shadowed.push((origin, target));
            }
            Some(existing) => existing.shadowed.push((origin, target)),
        }
    };

    for marker in MULTIPLE_MARKERS {
        add(marker, Target::Multiple, Origin::Marker);
    }
    for marker in UNKNOWN_MARKERS {
        add(marker, Target::Unknown, Origin::Marker);
    }
    for language in &file.languages {
        let target = || Target::Language(language.code.clone());
        add(&language.code, target(), Origin::Code);
        for alias in &language.aliases {
            add(alias, target(), Origin::Alias);
        }
        for variant in &language.variants {
            add(variant, target(), Origin::Code);
        }
        for name in &language.variant_names {
            add(name, target(), Origin::Name);
        }
        add(&language.en, target(), Origin::Name);
        if let Some(de) = &language.de {
            add(de, target(), Origin::Name);
        }
        if let Some(native) = &language.native {
            add(native, target(), Origin::Name);
        }
    }
    for (country, code) in &file.countries {
        add(country, Target::Language(code.clone()), Origin::Country);
    }
    for (value, code) in &file.extras {
        add(value, Target::Language(code.clone()), Origin::Extra);
    }

    let by_code = file
        .languages
        .iter()
        .enumerate()
        .map(|(index, language)| (language.code.clone(), index))
        .collect();

    Table {
        languages: file.languages,
        by_code,
        keys,
        territories: file.territories.iter().map(|t| t.to_lowercase()).collect(),
    }
}

/// `<language>-<country>` with a base language code and an ISO 3166
/// country code (`es-ar`, `ko-kr`) stands for the language itself:
/// country variants are not languages of their own.
fn country_variant(table: &Table, part: &str) -> Option<String> {
    let (language, country) = part.split_once('-')?;
    if !table.territories.contains(country) {
        return None;
    }
    let key = table.keys.get(language)?;
    match &key.target {
        Target::Language(code)
            if key.origin == Origin::Code
                && !key.ambiguous
                && language_in(table, code).is_some_and(|l| l.base.is_none()) =>
        {
            Some(code.clone())
        }
        _ => None,
    }
}

fn language_in<'a>(table: &'a Table, code: &str) -> Option<&'a Language> {
    table
        .by_code
        .get(code)
        .map(|&index| &table.languages[index])
}

/// Returns the table entry of a language code (as found in
/// [`ValueResult::languages`]).
pub fn language(code: &str) -> Option<&'static Language> {
    language_in(table(), code)
}

/// The lookup result of one part of a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartResult {
    pub part: String,
    pub target: Target,
    /// `None` when the part is not in the table at all.
    pub origin: Option<Origin>,
    /// The key exists but two languages claim it equally.
    pub ambiguous: bool,
    /// Entries for other targets that lost against the one used.
    pub shadowed: Vec<(Origin, Target)>,
}

/// What a whole language value resolves to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ValueResult {
    /// The cleaned value.
    pub cleaned: String,
    /// Languages found, as table codes, without duplicates.
    pub languages: Vec<String>,
    /// The value marks several languages without listing them.
    pub multiple: bool,
    /// Nothing usable was found.
    pub unknown: bool,
    pub parts: Vec<PartResult>,
}

/// Resolves one language value.
///
/// The parts of a split value are alternative spellings of the same
/// value (`中文, 汉语, 漢語`): as soon as one part is a known language,
/// unknown parts are ignored. Only when no part is known does the value
/// count as multiple (a marker part) or unknown.
///
/// A part the table does not know that has the form `<language>-<country>`
/// resolves to the language (`es-AR` is Spanish). Fixed mappings in the
/// table win over this rule (`zh-TW` is Traditional Chinese).
pub fn resolve(value: &str) -> ValueResult {
    let table = table();
    let cleaned = clean(value);

    let parts: Vec<PartResult> = cleaned
        .split(SEPARATORS)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| match table.keys.get(part) {
            Some(key) => PartResult {
                part: part.to_string(),
                target: if key.ambiguous {
                    Target::Unknown
                } else {
                    key.target.clone()
                },
                origin: Some(key.origin),
                ambiguous: key.ambiguous,
                shadowed: key.shadowed.clone(),
            },
            None => match country_variant(table, part) {
                Some(code) => PartResult {
                    part: part.to_string(),
                    target: Target::Language(code),
                    origin: Some(Origin::CountryVariant),
                    ambiguous: false,
                    shadowed: Vec::new(),
                },
                None => PartResult {
                    part: part.to_string(),
                    target: Target::Unknown,
                    origin: None,
                    ambiguous: false,
                    shadowed: Vec::new(),
                },
            },
        })
        .collect();

    let mut languages: Vec<String> = Vec::new();
    for part in &parts {
        if let Target::Language(code) = &part.target {
            if !languages.contains(code) {
                languages.push(code.clone());
            }
        }
    }
    let multiple = languages.is_empty() && parts.iter().any(|p| p.target == Target::Multiple);
    let unknown = languages.is_empty() && !multiple;

    ValueResult {
        cleaned,
        languages,
        multiple,
        unknown,
        parts,
    }
}

/// What is stored for an installed source whose list names its language as
/// `value`: the codes of the table, `multi` for a marker, and otherwise the
/// value as published.
pub fn installed_values(value: &str) -> Vec<String> {
    let result = resolve(value);
    if !result.languages.is_empty() {
        result.languages
    } else if result.multiple {
        vec!["multi".to_string()]
    } else if result.cleaned.is_empty() {
        Vec::new()
    } else {
        vec![value.trim().to_string()]
    }
}

/// Every language of the table, for showing names in the frontend.
pub fn languages() -> &'static [Language] {
    &table().languages
}

/// The filter categories of a source, built from all its language values.
///
/// A source is in every category listed here, so it always has at least
/// one: a source without any language value is unknown.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub struct SourceLanguages {
    /// Languages found, as table codes, without duplicates.
    pub languages: Vec<String>,
    /// A value marks several languages without listing them (`all`).
    pub multiple: bool,
    /// A value is unknown, or the source has no language value at all.
    pub unknown: bool,
}

/// Sorts a source into its filter categories:
/// - every language one of its values resolves to;
/// - "multiple languages" when a value is a marker like `all`;
/// - "unknown language" when a value is unknown or there is no value.
///
/// Known and unknown values mixed (`en`, `xyz`) give both the language and
/// unknown; a marker next to languages (`all`, `en`) gives both as well.
pub fn categorize(values: &[String]) -> SourceLanguages {
    let mut categories = SourceLanguages {
        unknown: values.is_empty(),
        ..Default::default()
    };
    for value in values {
        let result = resolve(value);
        for code in result.languages {
            if !categories.languages.contains(&code) {
                categories.languages.push(code);
            }
        }
        categories.multiple |= result.multiple;
        categories.unknown |= result.unknown;
    }
    categories
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn categorize_sorts_sources_into_categories() {
        let one = categorize(&values(&["English", "eng"]));
        assert_eq!(one.languages, vec!["en"]);
        assert!(!one.multiple && !one.unknown);

        let several = categorize(&values(&["en", "de", "fr"]));
        assert_eq!(several.languages, vec!["en", "de", "fr"]);
        assert!(!several.multiple && !several.unknown);

        let marker = categorize(&values(&["all"]));
        assert!(marker.languages.is_empty() && marker.multiple && !marker.unknown);

        let mixed = categorize(&values(&["en", "xyz"]));
        assert_eq!(mixed.languages, vec!["en"]);
        assert!(mixed.unknown && !mixed.multiple);

        let marker_and_language = categorize(&values(&["all", "en"]));
        assert_eq!(marker_and_language.languages, vec!["en"]);
        assert!(marker_and_language.multiple && !marker_and_language.unknown);

        let other = categorize(&values(&["other"]));
        assert!(other.languages.is_empty() && other.unknown);
    }

    #[test]
    fn installed_values_are_codes_where_the_table_knows_the_name() {
        assert_eq!(installed_values("English"), ["en"]);
        assert_eq!(installed_values("Multi"), ["multi"]);
        assert_eq!(installed_values(" Qqqsprache "), ["Qqqsprache"]);
        assert!(installed_values(" ").is_empty());
    }

    #[test]
    fn source_without_languages_is_unknown() {
        let none = categorize(&[]);
        assert!(none.languages.is_empty() && none.unknown && !none.multiple);
    }

    fn langs(value: &str) -> Vec<String> {
        resolve(value).languages
    }

    #[test]
    fn clean_removes_invisible_characters_and_lowercases() {
        assert_eq!(clean("\u{200E}العربية"), "العربية");
        assert_eq!(clean("\u{FEFF} Deutsch\u{00AD} "), "deutsch");
        assert_eq!(clean("Bahasa\u{00A0}\u{00A0}Indonesia"), "bahasa indonesia");
        assert_eq!(clean("РУССКИЙ"), "русский");
        assert_eq!(clean("pt_BR"), "pt-br");
        assert_eq!(clean("ΕΛΛΗΝΙΚΆ"), "ελληνικά");
    }

    #[test]
    fn clean_normalises_to_nfc() {
        // "ñ" as `n` + combining tilde.
        assert_eq!(clean("Espan\u{0303}ol"), "español");
    }

    #[test]
    fn every_spelling_of_german_is_german() {
        for value in [
            "de", "DE", "deu", "ger", "German", "deutsch", "Deutsch", "at",
        ] {
            assert_eq!(langs(value), vec!["de"], "{value}");
        }
    }

    #[test]
    fn script_and_region_variants_stay_their_own_language() {
        assert_eq!(langs("es-419"), vec!["es"]);
        assert_eq!(langs("zh-Hant"), vec!["zh-Hant"]);
        assert_eq!(langs("zh_hans"), vec!["zh-Hans"]);
        assert_eq!(langs("ar-001"), vec!["ar-001"]);
        assert_eq!(language("zh-Hant").unwrap().base.as_deref(), Some("zh"));
    }

    #[test]
    fn country_variants_are_their_language() {
        for (value, code) in [
            ("pt-BR", "pt"),
            ("pt_br", "pt"),
            ("Brazilian Portuguese", "pt"),
            ("en-US", "en"),
            ("en-GB", "en"),
            ("de-AT", "de"),
            ("es-MX", "es"),
            ("nl-BE", "nl"),
            ("Flämisch", "nl"),
            ("fa-AF", "fa"),
            ("Dari", "fa"),
            // Not in CLDR at all: folded by the `<language>-<country>` rule.
            ("es-AR", "es"),
            ("ko-KR", "ko"),
            ("fr-BE", "fr"),
        ] {
            assert_eq!(langs(value), vec![code], "{value}");
        }
        assert!(language("pt-BR").is_none());
    }

    #[test]
    fn fixed_extras_win_over_the_country_rule() {
        assert_eq!(langs("zh-CN"), vec!["zh-Hans"]);
        assert_eq!(langs("zh-TW"), vec!["zh-Hant"]);
        assert_eq!(langs("zh-tw"), vec!["zh-Hant"]);
        assert_eq!(langs("zh-HK"), vec!["zh-Hant"]);
        assert_eq!(langs("zh-hk"), vec!["zh-Hant"]);
        assert_eq!(langs("es-la"), vec!["es"]);
        assert_eq!(langs("Bahasa Indonesia"), vec!["id"]);
    }

    #[test]
    fn unknown_subtags_are_unknown_not_cut_back() {
        // `xx` is no country, `latn` no country either.
        for value in ["de-XX", "de-Latn", "xyz-US", "mww"] {
            let result = resolve(value);
            assert!(result.unknown, "{value}");
            assert!(result.languages.is_empty(), "{value}");
        }
    }

    #[test]
    fn language_code_wins_over_country() {
        assert_eq!(langs("uk"), vec!["uk"]);
        assert_eq!(langs("ua"), vec!["uk"]);
    }

    #[test]
    fn country_codes_from_the_approved_list() {
        assert_eq!(langs("US"), vec!["en"]);
        assert_eq!(langs("jp"), vec!["ja"]);
        assert_eq!(langs("mx"), vec!["es"]);
        // `ch` (Chamorro) and `tw` (Twi) are language codes: the code wins.
        assert_eq!(langs("ch"), vec!["ch"]);
        assert_eq!(langs("tw"), vec!["tw"]);
        for value in ["il", "in", "us-xx"] {
            assert!(resolve(value).unknown, "{value}");
        }
    }

    #[test]
    fn markers() {
        for value in ["all", "ALL", "Multi", "mul", "multisrc"] {
            let result = resolve(value);
            assert!(result.multiple && !result.unknown, "{value}");
        }
        let other = resolve("other");
        assert!(other.unknown && !other.multiple);
        assert!(resolve("").unknown);
        assert!(resolve("\u{200E}").unknown);
    }

    #[test]
    fn split_value_is_one_language() {
        assert_eq!(langs("中文, 汉语, 漢語"), vec!["zh"]);
        assert_eq!(langs("조선말, 한국어"), vec!["ko"]);
    }

    #[test]
    fn slash_does_not_split() {
        assert!(resolve("pt/br").unknown);
    }

    #[test]
    fn names_in_a_third_language_are_unknown() {
        assert!(resolve("Allemand").unknown);
    }

    #[test]
    fn lnreader_names() {
        for (value, code) in [
            // From the extras list: CLDR only knows "Indonesia".
            ("Bahasa Indonesia", "id"),
            ("English", "en"),
            ("Русский", "ru"),
            ("Español", "es"),
            ("\u{200E}العربية", "ar"),
            ("Türkçe", "tr"),
            ("Français", "fr"),
            ("Português", "pt"),
            ("Tiếng Việt", "vi"),
            ("ไทย", "th"),
            ("日本語", "ja"),
            ("Українська", "uk"),
            ("বাংলা", "bn"),
            ("Polski", "pl"),
        ] {
            assert_eq!(langs(value), vec![code], "{value}");
        }
    }
}
