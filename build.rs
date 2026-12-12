use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/lantoss.ico");
    generate_i18n();

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // The tray icon needs a separate HICON (Shell_NotifyIcon does not copy the
    // one embedded in the executable). Extract the 32x32/32bpp image from the
    // same .ico so the tray, window and taskbar icons stay in sync without
    // checking in a second binary asset.
    extract_tray_icon();

    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/lantoss.ico")
        .set(
            "FileDescription",
            "LanToss - fast, private, cross-platform LAN file transfer",
        )
        .set("ProductName", "LanToss")
        .set("OriginalFilename", "lantoss.exe")
        .set("LegalCopyright", "MIT License");

    if let Err(err) = resource.compile() {
        panic!("failed to embed Windows resources: {err}");
    }
}

// ---------------------------------------------------------------------------
// i18n generation (see docs/I18N.md)
//
// `assets/i18n/*.json` is the single source of truth. This script validates
// the catalogs and derives every other artifact from them:
//
//   OUT_DIR/i18n/data.json   embedded by the native runtime (src/i18n.rs)
//   OUT_DIR/i18n_gen.rs      generated `enum Tr` (one variant per key) plus
//                            the per-language plural rules
//   OUT_DIR/i18n/i18n.js     web-side data, loaded synchronously before app.js
//
// English (`en`) is the base language: it must be complete, and every other
// language may omit keys (runtime falls back to en) but may not disagree with
// en where it does translate: value kind (string vs plural object), plural
// categories and `{name}` placeholder sets must match.
// ---------------------------------------------------------------------------

const I18N_LANGUAGES: [&str; 6] = ["en", "es", "de", "fr", "it", "zh"];
const I18N_BASE: &str = "en";
const I18N_NAMESPACES: [&str; 3] = ["native", "web", "shared"];
const PLURAL_CATEGORIES: [&str; 5] = ["one", "two", "few", "many", "other"];

/// Language self-names are untranslatable constants: the picker always shows
/// each language in its own words, regardless of the active UI language.
const I18N_NATIVE_NAMES: [(&str, &str); 6] = [
    ("en", "English"),
    ("es", "Español"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("it", "Italiano"),
    ("zh", "中文"),
];

fn generate_i18n() {
    println!("cargo:rerun-if-changed=assets/i18n");

    let mut catalogs: BTreeMap<String, serde_json::Map<String, serde_json::Value>> =
        BTreeMap::new();
    for lang in I18N_LANGUAGES {
        let path = Path::new("assets/i18n").join(format!("{lang}.json"));
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()));
        let value: serde_json::Value = serde_json::from_str(&raw)
            .unwrap_or_else(|err| panic!("{} is not valid JSON: {err}", path.display()));
        let serde_json::Value::Object(map) = value else {
            panic!("{} must contain a JSON object", path.display());
        };
        catalogs.insert(lang.to_string(), map);
    }

    validate_i18n(&catalogs);

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR not set"));
    let i18n_dir = out_dir.join("i18n");
    std::fs::create_dir_all(&i18n_dir).expect("failed to create OUT_DIR/i18n");

    let data = serde_json::json!({
        "base": I18N_BASE,
        "languages": I18N_LANGUAGES,
        "tables": catalogs,
    });
    std::fs::write(
        i18n_dir.join("data.json"),
        serde_json::to_string(&data).expect("data.json serializes"),
    )
    .expect("failed to write data.json");

    std::fs::write(out_dir.join("i18n_gen.rs"), generate_native_rust())
        .expect("failed to write i18n_gen.rs");
    std::fs::write(i18n_dir.join("i18n.js"), generate_web_js(&catalogs))
        .expect("failed to write i18n.js");
}

fn validate_i18n(catalogs: &BTreeMap<String, serde_json::Map<String, serde_json::Value>>) {
    // Collect the union of keys and check the key pattern once.
    let mut all_keys: Vec<&String> = catalogs[I18N_BASE].keys().collect();
    for (lang, map) in catalogs {
        for key in map.keys() {
            if !valid_key(key) {
                panic!(
                    "{lang}: invalid key `{key}` (want native|web|shared + dot-separated segments)"
                );
            }
            if !all_keys.contains(&key) {
                all_keys.push(key);
            }
        }
    }
    all_keys.sort();
    all_keys.dedup();

    let base = &catalogs[I18N_BASE];
    for key in &all_keys {
        let Some(base_value) = base.get(*key) else {
            panic!("key `{key}` is missing from the base language {I18N_BASE}.json");
        };
        check_kind(I18N_BASE, key, base_value);

        let base_placeholders = placeholders_of(base_value);
        for lang in I18N_LANGUAGES {
            if lang == I18N_BASE {
                continue;
            }
            let Some(value) = catalogs[lang].get(*key) else {
                continue; // partial translation: runtime falls back to en
            };
            check_kind(lang, key, value);
            match (base_value, value) {
                (serde_json::Value::String(_), serde_json::Value::String(_)) => {}
                (serde_json::Value::Object(_), serde_json::Value::Object(_)) => {}
                _ => panic!(
                    "{lang}: `{key}` differs in kind from {I18N_BASE} (string vs plural object)"
                ),
            }
            let lang_placeholders = placeholders_of(value);
            if lang_placeholders != base_placeholders {
                panic!(
                    "{lang}: `{key}` placeholders {lang_placeholders:?} differ from {I18N_BASE} {base_placeholders:?}"
                );
            }
        }
    }
}

fn check_kind(lang: &str, key: &str, value: &serde_json::Value) {
    match value {
        serde_json::Value::String(text) => {
            if text.trim().is_empty() {
                panic!("{lang}: `{key}` is empty");
            }
        }
        serde_json::Value::Object(categories) => {
            if !categories.contains_key("other") {
                panic!("{lang}: plural object `{key}` must provide `other`");
            }
            for category in categories.keys() {
                if !PLURAL_CATEGORIES.contains(&category.as_str()) {
                    panic!("{lang}: `{key}` has unknown plural category `{category}`");
                }
            }
        }
        _ => panic!("{lang}: `{key}` must be a string or a plural object"),
    }
}

/// `{name}` placeholders, in order of first appearance.
fn placeholders_of(value: &serde_json::Value) -> Vec<String> {
    let collect = |text: &str, out: &mut Vec<String>| {
        let mut index = 0;
        while let Some(open) = text[index..].find('{') {
            let Some(rel_close) = text[index + open..].find('}') else {
                break;
            };
            let name = &text[index + open + 1..index + open + rel_close];
            if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                let name = name.to_string();
                if !out.contains(&name) {
                    out.push(name);
                }
            }
            index += open + rel_close + 1;
        }
    };
    let mut out = Vec::new();
    match value {
        serde_json::Value::String(text) => collect(text, &mut out),
        serde_json::Value::Object(categories) => {
            for text in categories.values() {
                if let serde_json::Value::String(text) = text {
                    collect(text, &mut out);
                }
            }
        }
        _ => {}
    }
    out
}

fn valid_key(key: &str) -> bool {
    let mut segments = key.split('.');
    let Some(namespace) = segments.next() else {
        return false;
    };
    if !I18N_NAMESPACES.contains(&namespace) {
        return false;
    }
    for segment in segments {
        let mut chars = segment.chars();
        let Some(first) = chars.next() else {
            return false;
        };
        if !first.is_ascii_lowercase() || !chars.all(|c| c.is_ascii_alphanumeric()) {
            return false;
        }
    }
    key.split('.').count() >= 3 // namespace + at least two segments
}

/// Generated code for the native runtime. Included by `src/i18n.rs` inside a
/// private module; `Lang` lives one module up.
fn generate_native_rust() -> String {
    let mut variants = String::new();
    let mut arms = String::new();
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for key in catalogs_all_keys() {
        let variant = variant_name(&key);
        if let Some(previous) = seen.get(&variant) {
            panic!("keys `{previous}` and `{key}` map to the same enum variant `{variant}`");
        }
        seen.insert(variant.clone(), key.clone());
        variants.push_str(&format!("    {variant},\n"));
        arms.push_str(&format!("            Tr::{variant} => {key:?},\n"));
    }

    let plural_arms = I18N_LANGUAGES
        .iter()
        .map(|lang| {
            format!(
                "        Lang::{} => {},\n",
                variant_name(lang),
                plural_rule_rust(lang)
            )
        })
        .collect::<String>();

    format!(
        r#"// @generated by build.rs from assets/i18n/*.json - do not edit.
use super::Lang;

/// One variant per catalog key; unknown keys are a compile error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tr {{
{variants}}}

impl Tr {{
    /// The catalog key this variant was generated from.
    pub fn key(self) -> &'static str {{
        match self {{
{arms}        }}
    }}
}}

/// Languages present in the catalog, in catalog order.
pub const LANGUAGES: &[&str] = &[{languages}];

/// Language self-names: untranslatable constants, always shown in their own
/// language so the picker looks right regardless of the active UI language.
pub const NATIVE_NAMES: &[(&str, &str)] = &[{names}];

/// The base language: complete catalog, fallback target.
pub const BASE_LANGUAGE: &str = {base:?};

/// The combined catalog, parsed once at runtime by `src/i18n.rs`.
pub static DATA: &str = include_str!(concat!(env!("OUT_DIR"), "/i18n/data.json"));

/// CLDR plural category for an integer count. es/it/fr add `many` for round
/// millions (1,000,000 / 2,000,000 / ...); fr additionally treats 0 as `one`
/// ("0 fichier"). Keep in sync with the JS rules generated into i18n.js.
pub fn plural_category(lang: Lang, count: i64) -> &'static str {{
    match lang {{
{plural_arms}    }}
}}

fn is_round_million(count: i64) -> bool {{
    count >= 1_000_000 && count % 1_000_000 == 0
}}
"#,
        variants = variants,
        arms = arms,
        languages = I18N_LANGUAGES
            .iter()
            .map(|l| format!("{l:?}"))
            .collect::<Vec<_>>()
            .join(", "),
        names = I18N_NATIVE_NAMES
            .iter()
            .map(|(code, name)| format!("({code:?}, {name:?})"))
            .collect::<Vec<_>>()
            .join(", "),
        base = I18N_BASE,
        plural_arms = plural_arms,
    )
}

fn catalogs_all_keys() -> Vec<String> {
    let path = Path::new("assets/i18n").join(format!("{I18N_BASE}.json"));
    let raw = std::fs::read_to_string(&path).expect("en.json readable");
    let value: serde_json::Value = serde_json::from_str(&raw).expect("en.json valid");
    let serde_json::Value::Object(map) = value else {
        panic!("en.json must be an object");
    };
    map.keys().cloned().collect()
}

/// `web.app.title` -> `WebAppTitle`; also `en` -> `En` for language codes.
fn variant_name(name: &str) -> String {
    name.split('.')
        .map(|segment| {
            let mut chars = segment.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

/// Which plural shape a language uses (see docs/I18N.md).
fn plural_rule_rust(lang: &str) -> &'static str {
    match plural_kind(lang) {
        PluralKind::OneOther => "if count == 1 { \"one\" } else { \"other\" }",
        PluralKind::OneManyOther => {
            "if count == 1 { \"one\" } else if is_round_million(count) { \"many\" } else { \"other\" }"
        }
        PluralKind::OneManyOtherFr => {
            "if count == 0 || count == 1 { \"one\" } else if is_round_million(count) { \"many\" } else { \"other\" }"
        }
        PluralKind::OtherOnly => "\"other\"",
    }
}

fn plural_rule_js(lang: &str) -> String {
    match plural_kind(lang) {
        PluralKind::OneOther => "(n) => (n === 1 ? \"one\" : \"other\")".to_string(),
        PluralKind::OneManyOther => format!(
            "(n) => (n === 1 ? \"one\" : ({is_million} ? \"many\" : \"other\"))",
            is_million = "Number.isInteger(n) && n >= 1000000 && n % 1000000 === 0"
        ),
        PluralKind::OneManyOtherFr => format!(
            "(n) => (n === 0 || n === 1 ? \"one\" : ({is_million} ? \"many\" : \"other\"))",
            is_million = "Number.isInteger(n) && n >= 1000000 && n % 1000000 === 0"
        ),
        PluralKind::OtherOnly => "() => \"other\"".to_string(),
    }
}

enum PluralKind {
    /// en, de: `n == 1`
    OneOther,
    /// es, it: plus `many` for round millions
    OneManyOther,
    /// fr: like es/it, but 0 is also `one`
    OneManyOtherFr,
    /// zh: no plural inflection
    OtherOnly,
}

fn plural_kind(lang: &str) -> PluralKind {
    match lang {
        "en" | "de" => PluralKind::OneOther,
        "es" | "it" => PluralKind::OneManyOther,
        "fr" => PluralKind::OneManyOtherFr,
        "zh" => PluralKind::OtherOnly,
        other => panic!("no plural rule for language `{other}` (add it to build.rs)"),
    }
}

/// Web-side data: only `web.*` and `shared.*` keys, all languages, plus the
/// plural rules and the constant language self-names. Loaded synchronously
/// before app.js so there is no first-paint flash.
fn generate_web_js(
    catalogs: &BTreeMap<String, serde_json::Map<String, serde_json::Value>>,
) -> String {
    let mut tables = serde_json::Map::new();
    for lang in I18N_LANGUAGES {
        let table: serde_json::Map<String, serde_json::Value> = catalogs[lang]
            .iter()
            .filter(|(key, _)| !key.starts_with("native."))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        tables.insert(lang.to_string(), serde_json::Value::Object(table));
    }
    let names: serde_json::Map<String, serde_json::Value> = I18N_NATIVE_NAMES
        .iter()
        .map(|(code, name)| {
            (
                code.to_string(),
                serde_json::Value::String(name.to_string()),
            )
        })
        .collect();
    let rules: Vec<String> = I18N_LANGUAGES
        .iter()
        .map(|lang| {
            format!(
                "{}: {}",
                serde_json::to_string(lang).unwrap(),
                plural_rule_js(lang)
            )
        })
        .collect();

    format!(
        "// @generated by build.rs from assets/i18n/*.json - do not edit.\nwindow.I18N = {{\n  base: {base:?},\n  languages: {languages},\n  nativeNames: {names},\n  plural: {{\n    {rules}\n  }},\n  tables: {tables}\n}};\n",
        base = I18N_BASE,
        languages = serde_json::to_string(&I18N_LANGUAGES).unwrap(),
        names = serde_json::to_string(&serde_json::Value::Object(names)).unwrap(),
        rules = rules.join(",\n    "),
        tables = serde_json::to_string(&serde_json::Value::Object(tables)).unwrap(),
    )
}

fn extract_tray_icon() {
    let ico = std::fs::read("assets/lantoss.ico").expect("assets/lantoss.ico is missing");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    for index in 0..count {
        let entry = 6 + 16 * index;
        let width = ico[entry];
        let height = ico[entry + 1];
        let bits = u16::from_le_bytes([ico[entry + 6], ico[entry + 7]]) as usize;
        let size = u32::from_le_bytes([
            ico[entry + 8],
            ico[entry + 9],
            ico[entry + 10],
            ico[entry + 11],
        ]) as usize;
        let start = u32::from_le_bytes([
            ico[entry + 12],
            ico[entry + 13],
            ico[entry + 14],
            ico[entry + 15],
        ]) as usize;
        // A zero height in the ICO directory means 256 pixels; skip it.
        if width == 32 && height == 32 && bits == 32 {
            let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR not set"))
                .join("lantoss_tray.bin");
            std::fs::write(out, &ico[start..start + size]).expect("failed to write tray icon");
            return;
        }
    }
    panic!("assets/lantoss.ico has no 32x32/32bpp image for the tray icon");
}
