//! Writes the language check table: every language value of a catalog
//! (the JSON array the server returns for the available sources) plus a
//! fixed set of test values, with what `shared::languages` makes of them.
//!
//! cargo run -p shared --example language_report -- <catalog.json> <report.md>

use std::collections::BTreeMap;

use shared::languages::{self, Origin, Target, COLLISION_CODES};

const TEST_VALUES: &[&str] = &[
    "German",
    "Deutsch",
    "ger",
    "deu",
    "DE",
    "de-AT",
    "Allemand",
    "US",
    "",
    "\u{200E}Deutsch",
    "\u{FEFF}en\u{200B}",
    "Deutsch\u{00A0}",
    "pt/br",
    "de-XX",
];

fn visible(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        if c.is_control()
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}' | '\u{00AD}' | '\u{00A0}')
        {
            out.push_str(&format!("⟨U+{:04X}⟩", c as u32));
        } else if c == '|' {
            out.push_str("\\|");
        } else {
            out.push(c);
        }
    }
    if out.is_empty() {
        "(leer)".to_string()
    } else {
        out
    }
}

fn name_of(code: &str) -> String {
    match languages::language(code) {
        Some(language) => format!(
            "{} ({})",
            language.de.as_deref().unwrap_or(&language.en),
            code
        ),
        None => code.to_string(),
    }
}

fn origin_text(origin: Origin) -> &'static str {
    match origin {
        Origin::Marker => "Marker",
        Origin::Extra => "Zusatzliste",
        Origin::CountryVariant => "Sprache-Land, Land entfernt",
        Origin::Code => "Sprachcode",
        Origin::Alias => "ISO-Code (3-stellig/alt)",
        Origin::Country => "Länderkürzel",
        Origin::Name => "Name",
    }
}

fn target_text(target: &Target) -> String {
    match target {
        Target::Language(code) => name_of(code),
        Target::Multiple => "Mehrere Sprachen".to_string(),
        Target::Unknown => "Unbekannte Sprache".to_string(),
    }
}

fn row(value: &str, count: Option<usize>) -> String {
    let result = languages::resolve(value);

    let (outcome, category) = if !result.languages.is_empty() {
        let names = result
            .languages
            .iter()
            .map(|code| name_of(code))
            .collect::<Vec<_>>()
            .join(", ");
        let category = if result.languages.len() > 1 {
            "mehrere Sprachen aufgelistet"
        } else {
            "Sprache"
        };
        (names, category)
    } else if result.multiple {
        ("–".to_string(), "Mehrere Sprachen")
    } else {
        ("–".to_string(), "Unbekannte Sprache")
    };

    let mut notes: Vec<String> = Vec::new();
    for part in &result.parts {
        let prefix = if result.parts.len() > 1 {
            format!("„{}“: ", part.part)
        } else {
            String::new()
        };
        match part.origin {
            None => {
                if result.languages.is_empty() {
                    notes.push(format!("{prefix}nicht in der Tabelle"));
                } else {
                    notes.push(format!("{prefix}nicht in der Tabelle, ignoriert"));
                }
            }
            Some(origin) => {
                let mut note = format!("{prefix}{}", origin_text(origin));
                if part.ambiguous {
                    let others = part
                        .shadowed
                        .iter()
                        .map(|(_, target)| target_text(target))
                        .collect::<Vec<_>>()
                        .join(", ");
                    note.push_str(&format!(" – MEHRDEUTIG, auch: {others}"));
                }
                if COLLISION_CODES.contains(&part.part.as_str()) {
                    note.push_str(" – KOLLISIONSCODE (auch Länderkürzel)");
                }
                let mut lost = part
                    .shadowed
                    .iter()
                    .filter(|_| !part.ambiguous)
                    .map(|(origin, target)| {
                        format!("{} {}", origin_text(*origin), target_text(target))
                    })
                    .collect::<Vec<_>>();
                lost.dedup();
                if !lost.is_empty() {
                    note.push_str(&format!(" – verdrängt: {}", lost.join(", ")));
                }
                notes.push(note);
            }
        }
    }

    format!(
        "| {} | {} | {} | {} | {} | {} |",
        visible(value),
        count
            .map(|c| c.to_string())
            .unwrap_or_else(|| "Test".to_string()),
        visible(&result.cleaned),
        outcome,
        category,
        notes.join("; ")
    )
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let catalog_path = args.get(1).expect("catalog path");
    let report_path = args.get(2).expect("report path");

    let catalog: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(catalog_path).unwrap()).unwrap();

    let mut values: BTreeMap<String, usize> = BTreeMap::new();
    let mut empty_lists = 0;
    for source in &catalog {
        let list = source["languages"].as_array().cloned().unwrap_or_default();
        if list.is_empty() {
            empty_lists += 1;
        }
        for value in list {
            if let Some(value) = value.as_str() {
                *values.entry(value.to_string()).or_default() += 1;
            }
        }
    }

    let header =
        "| Wert | Anzahl | gesäubert | Ergebnis | Kategorie | Hinweis |\n|---|---|---|---|---|---|";

    let mut out = String::new();
    out.push_str("# Sprach-Prüftabelle\n\n");
    out.push_str(&format!(
        "{} Quellen im Katalog, {} verschiedene Sprachwerte, {} Quellen ohne Sprachangabe.\n\n",
        catalog.len(),
        values.len(),
        empty_lists
    ));

    let mut unknown = Vec::new();
    let mut flagged = Vec::new();
    let mut normal = Vec::new();
    for (value, count) in &values {
        let line = row(value, Some(*count));
        let result = languages::resolve(value);
        if result.unknown {
            unknown.push(line);
        } else if line.contains("KOLLISIONSCODE")
            || line.contains("MEHRDEUTIG")
            || line.contains("Länderkürzel")
            || line.contains("Zusatzliste")
            || line.contains("Land entfernt")
            || line.contains("verdrängt")
            || line.contains("ignoriert")
        {
            flagged.push(line);
        } else {
            normal.push(line);
        }
    }

    // Characters that might separate several languages in one value but
    // are not split at.
    let suspicious: Vec<&String> = values
        .keys()
        .filter(|value| {
            value
                .chars()
                .any(|c| matches!(c, '/' | '|' | '&' | '+' | '·'))
        })
        .collect();

    out.push_str(&format!(
        "## 1. Unbekannte Sprache ({})\n\n{header}\n",
        unknown.len()
    ));
    out.push_str(&unknown.join("\n"));
    out.push_str(&format!("\n\n## 2. Markiert: Kollisionscode, Länderkürzel, mehrdeutig, verdrängt oder Teil ignoriert ({})\n\n{header}\n", flagged.len()));
    out.push_str(&flagged.join("\n"));
    out.push_str(&format!(
        "\n\n## 3. Testwerte ({})\n\n{header}\n",
        TEST_VALUES.len()
    ));
    out.push_str(
        &TEST_VALUES
            .iter()
            .map(|value| row(value, None))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    out.push_str(&format!(
        "\n\n## 4. Weitere Trennzeichen im Katalog\n\n{}\n",
        if suspicious.is_empty() {
            "Keine Werte mit / | & + · gefunden.".to_string()
        } else {
            suspicious
                .iter()
                .map(|v| format!("- {}", visible(v)))
                .collect::<Vec<_>>()
                .join("\n")
        }
    ));
    out.push_str(&format!(
        "\n## 5. Eindeutig zugeordnet ({})\n\n{header}\n",
        normal.len()
    ));
    out.push_str(&normal.join("\n"));
    out.push('\n');

    // Completeness: every source must land in at least one category.
    let mut per_category: BTreeMap<String, usize> = BTreeMap::new();
    let mut without_category = Vec::new();
    let mut listed_several = 0;
    for source in &catalog {
        let values: Vec<String> = source["languages"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        let categories = languages::categorize(&values);
        if categories.languages.is_empty() && !categories.multiple && !categories.unknown {
            without_category.push(source["name"].as_str().unwrap_or("?").to_string());
        }
        if categories.languages.len() > 1 {
            listed_several += 1;
        }
        for code in &categories.languages {
            *per_category.entry(name_of(code)).or_default() += 1;
        }
        if categories.multiple {
            *per_category
                .entry("Mehrere Sprachen".to_string())
                .or_default() += 1;
        }
        if categories.unknown {
            *per_category
                .entry("Unbekannte Sprache".to_string())
                .or_default() += 1;
        }
    }
    out.push_str(&format!(
        "\n## 6. Vollständigkeit\n\n{} von {} Quellen ohne Kategorie{}\n\n{} Quellen geben mehrere Sprachen an und stehen unter jeder davon.\n\n| Kategorie | Quellen |\n|---|---|\n",
        without_category.len(),
        catalog.len(),
        if without_category.is_empty() {
            "."
        } else {
            ": FEHLER"
        },
        listed_several
    ));
    let mut counts: Vec<_> = per_category.into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for (category, count) in counts {
        out.push_str(&format!("| {category} | {count} |\n"));
    }

    std::fs::write(report_path, out).unwrap();
    assert!(
        without_category.is_empty(),
        "sources without category: {without_category:?}"
    );
}
