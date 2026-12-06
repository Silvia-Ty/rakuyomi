#!/usr/bin/env python3
"""Generates backend/shared/src/languages/table.json from Unicode CLDR.

Usage: scripts/generate-language-table.py [CLDR_TAG]   (default: 49.0.0)

The table lists every language CLDR names in English, with its English,
German and own-language name and its three-letter ISO 639 codes. The
values are written as CLDR publishes them: the backend cleans them
(`languages::clean`) when it builds its lookup, so the table and the
runtime always use the same cleaning function.
"""

import json
import os
import sys
import urllib.request

CLDR_TAG = sys.argv[1] if len(sys.argv) > 1 else "49.0.0"
BASE = f"https://raw.githubusercontent.com/unicode-org/cldr-json/{CLDR_TAG}/cldr-json"
OUT = os.path.join(
    os.path.dirname(os.path.abspath(__file__)),
    "..", "backend", "shared", "src", "languages", "table.json",
)

# CLDR codes that are not a language.
SKIPPED_CODES = {"mul", "und", "zxx", "mis"}
# Deprecated codes that must not be mapped (decided by the user: `in`
# means India far more often than the old Indonesian code).
SKIPPED_ALIASES = {"in"}
# Country codes that clearly mean one language; approved by the user.
COUNTRIES = {
    "us": "en", "gb": "en", "jp": "ja", "cn": "zh", "cz": "cs", "dk": "da",
    "gr": "el", "ua": "uk", "vn": "vi", "mx": "es", "at": "de", "ir": "fa",
}
# Fixed mappings for spellings CLDR does not have; each one approved by the
# user. Missing spellings reported in an issue are added here.
EXTRAS = {
    "Bahasa Indonesia": "id",
    # Meant as Latin America, although `LA` is the code of Laos. Spanish
    # stays one language (decided by the user).
    "es-la": "es",
    # Chinese is mapped by script, not by country.
    "zh-CN": "zh-Hans",
    "zh-TW": "zh-Hant",
    "zh-HK": "zh-Hant",
}
# CLDR region codes that are not a country.
# Region variants that are folded into their language like country variants.
FOLDED_REGIONS = {"es-419"}

NOT_COUNTRIES = {"EU", "EZ", "UN", "QO", "ZZ", "XA", "XB"}


def fetch(path):
    with urllib.request.urlopen(f"{BASE}/{path}") as response:
        return json.load(response)


def names_of(locale):
    data = fetch(f"cldr-localenames-full/main/{locale}/languages.json")
    return data["main"][locale]["localeDisplayNames"]["languages"]


def territories_of(locale):
    data = fetch(f"cldr-localenames-full/main/{locale}/territories.json")
    return data["main"][locale]["localeDisplayNames"]["territories"]


def main():
    english = names_of("en")
    german = names_of("de")
    locales = set(fetch("cldr-core/availableLocales.json")["availableLocales"]["full"])
    aliases = fetch("cldr-core/supplemental/aliases.json")["supplemental"]["metadata"]["alias"]["languageAlias"]

    codes = sorted(
        code for code in english
        if code not in SKIPPED_CODES and "-alt-" not in code and "-menu-" not in code
    )

    own_names_cache = {}

    def own_name(code):
        base = code.split("-")[0]
        for locale in (code, base):
            if locale not in locales:
                continue
            if locale not in own_names_cache:
                own_names_cache[locale] = names_of(locale)
            name = own_names_cache[locale].get(code)
            if name:
                return name
        return None

    territories_cache = {}

    def composed_name(code, names, locale):
        """`Portugiesisch (Brasilien)` for a regional variant CLDR does not
        name itself, built from CLDR base language and territory names."""
        base, _, region = code.partition("-")
        if not region or base not in names or locale not in locales:
            return None
        if locale not in territories_cache:
            territories_cache[locale] = territories_of(locale)
        territory = territories_cache[locale].get(region.upper())
        if not territory:
            return None
        return f"{names[base]} ({territory})"

    entries = []
    for code in codes:
        base = code.split("-")[0]
        alias_codes = sorted(
            alias for alias, target in aliases.items()
            if target.get("_replacement") == code
            and alias not in SKIPPED_ALIASES
            and alias not in english
            and "_" not in alias and "-" not in alias
        )
        entry = {"code": code}
        if base != code:
            entry["base"] = base
        entry["en"] = english[code]
        if code in german:
            entry["de"] = german[code]
        else:
            composed = composed_name(code, german, "de")
            if composed:
                entry["de"] = composed
        native = own_name(code)
        if not native and base in locales:
            if base not in own_names_cache:
                own_names_cache[base] = names_of(base)
            native = composed_name(code, own_names_cache[base], base)
        if native:
            entry["native"] = native
        if alias_codes:
            entry["aliases"] = alias_codes
        entries.append(entry)

    # Country variants (`pt-BR`, `nl-BE`, `fa-AF`) are not languages of
    # their own (decided by the user): their code, names and aliases are
    # folded into the base language, and so is `es-419` (Spanish is one
    # language, decided by the user). Script and other region variants
    # (`zh-Hant`, `ar-001`) stay entries of their own.
    territories = sorted(
        code for code in territories_of("en")
        if len(code) == 2 and code.isalpha() and code not in NOT_COUNTRIES
    )
    by_code = {entry["code"]: entry for entry in entries}
    kept = []
    for entry in entries:
        base, _, region = entry["code"].partition("-")
        foldable = region in territories or entry["code"] in FOLDED_REGIONS
        if not foldable or base not in by_code:
            kept.append(entry)
            continue
        target = by_code[base]
        target.setdefault("variants", []).append(entry["code"])
        names = target.setdefault("variant_names", [])
        for key in ("en", "de", "native"):
            if key in entry and entry[key] not in names:
                names.append(entry[key])
        if "aliases" in entry:
            target["aliases"] = sorted(set(target.get("aliases", [])) | set(entry["aliases"]))
    entries = kept

    with open(OUT, "w", encoding="utf-8", newline="\n") as out:
        out.write("{\n")
        out.write(f'  "source": {json.dumps(f"Unicode CLDR {CLDR_TAG} (cldr-json); ISO 639 codes as listed by CLDR")},\n')
        out.write('  "generated_by": "scripts/generate-language-table.py",\n')
        out.write(f'  "countries": {json.dumps(COUNTRIES, sort_keys=True)},\n')
        out.write(f'  "extras": {json.dumps(EXTRAS, ensure_ascii=False)},\n')
        out.write(f'  "territories": {json.dumps(territories)},\n')
        out.write('  "languages": [\n')
        out.write(",\n".join(
            "    " + json.dumps(entry, ensure_ascii=False) for entry in entries
        ))
        out.write("\n  ]\n}\n")

    print(f"{len(entries)} languages written to {os.path.normpath(OUT)}")


if __name__ == "__main__":
    main()
