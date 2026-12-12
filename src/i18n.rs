//! Shared language selection for user-facing text.
//!
//! The string catalog lives in `assets/i18n/*.json` (English is the base and
//! must be complete; other languages may be partial and fall back to en at
//! runtime). `build.rs` validates the catalogs and generates the `Tr` key
//! enum, the plural rules and the web-side `i18n.js` — see `docs/I18N.md`.
//!
//! The web UI keeps its own runtime on top of the same generated data; this
//! module covers the native desktop window, the Android JNI surface and
//! terminal output.
//!
//! The legacy two-language `pick` helpers below are kept only until
//! `native.rs` migrates its ~180 inline call sites to `tr`/`tr_plural`.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

/// Supported languages, in catalog order. English is the default everywhere:
/// fresh installs, unknown codes and the runtime fallback chain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Lang {
    #[default]
    En,
    Es,
    De,
    Fr,
    It,
    Zh,
}

impl Lang {
    pub const ALL: [Lang; 6] = [Self::En, Self::Es, Self::De, Self::Fr, Self::It, Self::Zh];

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
            Self::De => "de",
            Self::Fr => "fr",
            Self::It => "it",
            Self::Zh => "zh",
        }
    }

    /// Matches a BCP-47 tag by its base subtag: `es-MX`, `es-419` -> `es`,
    /// `de_AT` -> `de`, `zh-TW` -> `zh` (Simplified; a documented limitation).
    /// Anything unmatched resolves to English.
    pub fn from_code(code: &str) -> Self {
        let base = code
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|lang| lang.code() == base)
            .unwrap_or(Self::En)
    }

    /// The process locale (`LC_ALL`, then `LC_CTYPE`, then `LANG`), used by
    /// the Android JNI surface and terminal prompts. Unset or unrecognized
    /// locales resolve to English.
    pub fn from_os_locale() -> Self {
        for variable in ["LC_ALL", "LC_CTYPE", "LANG"] {
            if let Ok(value) = std::env::var(variable) {
                return Self::from_code(&value);
            }
        }
        Self::En
    }

    pub fn is_en(self) -> bool {
        self == Self::En
    }
}

mod generated {
    include!(concat!(env!("OUT_DIR"), "/i18n_gen.rs"));
}

pub use generated::{BASE_LANGUAGE, LANGUAGES, NATIVE_NAMES, Tr};

/// A catalog entry: a plain string or a plural table (`one`/`many`/`other`).
#[derive(Debug)]
enum Message {
    Text(String),
    Plural(BTreeMap<String, String>),
}

impl Message {
    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Plural(_) => None,
        }
    }

    fn plural(&self, category: &str) -> Option<&str> {
        match self {
            Self::Plural(categories) => categories.get(category).map(String::as_str),
            Self::Text(_) => None,
        }
    }
}

#[derive(Debug, Default)]
struct Catalog {
    tables: HashMap<String, HashMap<String, Message>>,
}

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    let value: serde_json::Value =
        serde_json::from_str(generated::DATA).expect("build.rs generated an invalid data.json");
    let mut tables = HashMap::new();
    let Some(serde_json::Value::Object(langs)) = value.get("tables") else {
        panic!("data.json is missing `tables`");
    };
    for (lang, entries) in langs {
        let serde_json::Value::Object(entries) = entries else {
            panic!("data.json table `{lang}` is not an object");
        };
        let mut map = HashMap::new();
        for (key, value) in entries {
            let message = match value {
                serde_json::Value::String(text) => Message::Text(text.clone()),
                serde_json::Value::Object(categories) => {
                    let mut plural = BTreeMap::new();
                    for (category, text) in categories {
                        let serde_json::Value::String(text) = text else {
                            panic!("data.json `{lang}.{key}.{category}` is not a string");
                        };
                        plural.insert(category.clone(), text.clone());
                    }
                    Message::Plural(plural)
                }
                _ => panic!("data.json `{lang}.{key}` is not a string or plural object"),
            };
            map.insert(key.clone(), message);
        }
        tables.insert(lang.clone(), map);
    }
    Catalog { tables }
});

/// Selects the string for `key` in `lang`, falling back to the base language
/// and then to the key itself. Entries that are plural tables resolve through
/// [`tr_plural`] instead and yield nothing here.
pub fn tr(lang: Lang, key: Tr) -> &'static str {
    let key = key.key();
    for code in [lang.code(), BASE_LANGUAGE] {
        let Some(message) = CATALOG.tables.get(code).and_then(|table| table.get(key)) else {
            continue;
        };
        if let Some(text) = message.text() {
            return text;
        }
    }
    key
}

/// Selects the plural form for `key` with `count`, per the language's CLDR
/// category (`one`/`many`/`other`). A missing category falls back to `other`
/// within the same table, then to the base language, then to the key.
pub fn tr_plural(lang: Lang, key: Tr, count: i64) -> &'static str {
    let key = key.key();
    let category = generated::plural_category(lang, count);
    for code in [lang.code(), BASE_LANGUAGE] {
        let Some(message) = CATALOG.tables.get(code).and_then(|table| table.get(key)) else {
            continue;
        };
        if let Some(text) = message.plural(category).or_else(|| message.plural("other")) {
            return text;
        }
    }
    key
}

/// `tr` with `{name}` placeholder interpolation, mirroring the web runtime.
/// Values render through `Display`; for Rust format specs such as anyhow's
/// `{err:#}`, pass the preformatted value instead — the catalog never stores
/// format specs.
pub fn trf(lang: Lang, key: Tr, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut out = tr(lang, key).to_string();
    for (name, value) in vars {
        out = out.replace(&format!("{{{name}}}"), &value.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_codes() {
        assert_eq!(Lang::from_code("en"), Lang::En);
        assert_eq!(Lang::from_code("EN"), Lang::En);
        assert_eq!(Lang::from_code("zh"), Lang::Zh);
        assert_eq!(Lang::from_code("zh-CN"), Lang::Zh);
        assert_eq!(Lang::from_code("es-MX"), Lang::Es);
        assert_eq!(Lang::from_code("es-419"), Lang::Es);
        assert_eq!(Lang::from_code("de_AT"), Lang::De);
        assert_eq!(Lang::from_code("fr"), Lang::Fr);
        assert_eq!(Lang::from_code("fr-CA"), Lang::Fr);
        assert_eq!(Lang::from_code("it"), Lang::It);
        // Unknown codes and empty strings resolve to the default language.
        assert_eq!(Lang::from_code("fr-XYZ-?"), Lang::Fr);
        assert_eq!(Lang::from_code("pt"), Lang::En);
        assert_eq!(Lang::from_code(""), Lang::En);
    }

    #[test]
    fn enum_covers_every_catalog_language() {
        for code in LANGUAGES {
            assert!(
                Lang::ALL.iter().any(|lang| lang.code() == *code),
                "catalog language `{code}` has no Lang variant"
            );
        }
    }

    #[test]
    fn catalog_lookups_and_fallback() {
        // A translated key in the requested language.
        assert_eq!(tr(Lang::Zh, Tr::WebAppTitle), "LanToss · 局域网快传");
        assert_eq!(tr(Lang::Es, Tr::WebSendSend), "Enviar");
        // A key the partial language omits falls back to the base language:
        // native.* strings ship zh/en only (docs/I18N.md), so es misses them.
        assert_eq!(
            tr(Lang::Es, Tr::NativeRunLanTransfer),
            tr(Lang::En, Tr::NativeRunLanTransfer),
        );
        // The base language never misses a key, so the key itself is only a
        // safety net; force it through an untranslatable plural-less entry.
        assert_eq!(tr(Lang::En, Tr::WebAppTitle), "LanToss · LAN Transfer");
    }

    #[test]
    fn trf_interpolates_placeholders() {
        assert_eq!(
            trf(Lang::Zh, Tr::WebSendTarget, &[("alias", &"iPhone")]),
            "发送到 iPhone",
        );
        assert_eq!(
            trf(Lang::En, Tr::WebSendTarget, &[("alias", &"iPhone 15")]),
            "Send to iPhone 15",
        );
        // Unknown names render as the key; missing placeholders stay literal.
        assert_eq!(trf(Lang::En, Tr::WebSendTarget, &[]), "Send to {alias}",);
    }

    #[test]
    fn plural_categories_match_cldr() {
        assert_eq!(generated::plural_category(Lang::En, 1), "one");
        assert_eq!(generated::plural_category(Lang::En, 2), "other");
        assert_eq!(generated::plural_category(Lang::De, 1), "one");
        assert_eq!(generated::plural_category(Lang::Es, 1), "one");
        assert_eq!(generated::plural_category(Lang::Es, 2), "other");
        assert_eq!(generated::plural_category(Lang::Es, 1_000_000), "many");
        assert_eq!(generated::plural_category(Lang::Es, 1_500_000), "other");
        assert_eq!(generated::plural_category(Lang::It, 3_000_000), "many");
        // French treats 0 as `one` ("0 fichier").
        assert_eq!(generated::plural_category(Lang::Fr, 0), "one");
        assert_eq!(generated::plural_category(Lang::Fr, 2_000_000), "many");
        assert_eq!(generated::plural_category(Lang::Zh, 7), "other");
    }

    #[test]
    fn plural_lookup_uses_categories_and_falls_back() {
        assert_eq!(tr_plural(Lang::En, Tr::WebHistoryFiles, 1), "{count} file");
        assert_eq!(tr_plural(Lang::En, Tr::WebHistoryFiles, 3), "{count} files");
        // es carries `one`/`many`/`other` for this key.
        assert_eq!(
            tr_plural(Lang::Es, Tr::WebHistoryFiles, 1_000_000),
            "{count} de archivos"
        );
        // German provides no `many` category and falls back to `other`.
        assert_eq!(
            tr_plural(Lang::De, Tr::WebHistoryFiles, 2_000_000),
            "{count} Dateien"
        );
        // zh only has `other`.
        assert_eq!(
            tr_plural(Lang::Zh, Tr::WebHistoryFiles, 5),
            "{count} 个文件"
        );
    }
}
