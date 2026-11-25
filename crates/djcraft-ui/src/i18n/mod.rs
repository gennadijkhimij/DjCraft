//! UI localisation, the PdfCraft scheme in miniature. Strings in code stay English and are the
//! lookup keys; a per-language catalog (`uk.tsv`, format in its header) maps them to display
//! text. A string without a translation shows in English, so coverage can grow step by step.
//!
//! - [`tl!`](crate::tl): a plain string in the current language.
//! - [`fmt`]: fill `{name}` placeholders after translating (translators may reorder them).
//! - [`trn`]: plural-aware; the catalog's `@plural` row lists the language's forms.
//!
//! Adding a language: put `xx.tsv` next to `uk.tsv` and add one row to [`LANGUAGES`].

mod catalog;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use catalog::Catalog;

/// The `language` setting that follows the system locale.
pub const AUTO: &str = "auto";

pub struct LangInfo {
    /// BCP 47 code, lowercase. Also the `language` setting value.
    pub code: &'static str,
    /// The language's name in itself.
    pub name: &'static str,
    source: &'static str,
    plural: fn(u64) -> usize,
    catalog: OnceLock<Catalog>,
}

fn plural_one_other(n: u64) -> usize {
    usize::from(n != 1)
}

/// Ukrainian (CLDR `uk`, integer counts): one (1, 21), few (2–4, 22–24), many (0, 5–20).
fn plural_ukrainian(n: u64) -> usize {
    match n % 100 {
        11..=14 => 2,
        _ => match n % 10 {
            1 => 0,
            2..=4 => 1,
            _ => 2,
        },
    }
}

pub static LANGUAGES: [LangInfo; 2] = [
    LangInfo { code: "en", name: "English", source: "", plural: plural_one_other, catalog: OnceLock::new() },
    LangInfo {
        code: "uk",
        name: "Українська",
        source: include_str!("uk.tsv"),
        plural: plural_ukrainian,
        catalog: OnceLock::new(),
    },
];

static CURRENT: AtomicUsize = AtomicUsize::new(0);

impl LangInfo {
    fn catalog(&self) -> &Catalog {
        self.catalog.get_or_init(|| {
            let (cat, errors) = Catalog::parse(self.source);
            for e in errors {
                log::warn!("{}.tsv: {e}", self.code);
            }
            cat
        })
    }
}

/// The current UI language.
pub fn current() -> &'static LangInfo {
    LANGUAGES.get(CURRENT.load(Ordering::Relaxed)).unwrap_or(&LANGUAGES[0])
}

/// Switch the UI language: a code from [`LANGUAGES`] or [`AUTO`] (system locale, else English).
pub fn set_language(setting: &str) {
    let code = if setting == AUTO { system_language() } else { setting.to_string() };
    let idx = LANGUAGES.iter().position(|l| l.code == code).unwrap_or(0);
    CURRENT.store(idx, Ordering::Relaxed);
}

/// The UI language for the `auto` setting. A supported language the user prefers for Windows
/// itself wins, unless it is English: Ukrainian users often run an English Windows with Ukrainian
/// regional settings, so then the regional format decides (`uk-UA` → `uk`). Otherwise English.
pub fn system_language() -> String {
    let preferred: Vec<String> = sys_locale::get_locales().collect();
    pick_language(&preferred, regional_format().as_deref()).to_string()
}

fn pick_language(preferred: &[String], regional: Option<&str>) -> &'static str {
    let primary = |l: &str| l.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    let supported = |code: String| LANGUAGES.iter().find(|l| l.code == code).map(|l| l.code);
    if let Some(code) = preferred.iter().map(|l| primary(l)).filter_map(supported).find(|&c| c != "en") {
        return code;
    }
    regional.map(primary).and_then(supported).unwrap_or("en")
}

/// The user's regional format (Control Panel → Region), e.g. `uk-UA`.
#[cfg(windows)]
fn regional_format() -> Option<String> {
    windows_registry::CURRENT_USER.open(r"Control Panel\International").ok()?.get_string("LocaleName").ok()
}

#[cfg(not(windows))]
fn regional_format() -> Option<String> {
    std::env::var("LC_ALL").or_else(|_| std::env::var("LC_MESSAGES")).or_else(|_| std::env::var("LANG")).ok()
}

/// `s` in the current language.
pub fn t(s: &'static str) -> &'static str {
    current().catalog().get(s).unwrap_or(s)
}

/// `s` in the current language with `{name}` placeholders filled from `args`.
pub fn fmt(s: &'static str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    fill(t(s), args)
}

/// Plural-aware: `forms` is `"one|other"` English; `{n}` and `args` are filled in.
pub fn trn(forms: &'static str, n: u64, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    let lang = current();
    let idx = (lang.plural)(n);
    let chosen = match lang.catalog().plural(forms) {
        Some(list) => list.get(idx).or(list.last()).map(String::as_str).unwrap_or(forms),
        None => {
            let mut en = forms.split('|');
            let one = en.next().unwrap_or(forms);
            if n == 1 { one } else { en.next().unwrap_or(one) }
        }
    };
    let mut all: Vec<(&str, &dyn std::fmt::Display)> = vec![("n", &n)];
    all.extend_from_slice(args);
    fill(chosen, &all)
}

fn fill(template: &str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut out = template.to_string();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), &value.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ukrainian_catalog_parses_cleanly() {
        let (_, errors) = Catalog::parse(LANGUAGES[1].source);
        assert!(errors.is_empty(), "{errors:#?}");
    }

    /// Every `tl!`, `fmt` and `trn` string in the UI sources has a Ukrainian translation.
    #[test]
    fn ukrainian_covers_every_ui_string() {
        let (cat, _) = Catalog::parse(LANGUAGES[1].source);
        let sources = [
            include_str!("../app.rs"),
            include_str!("../view.rs"),
            include_str!("../create_ui.rs"),
            include_str!("../home.rs"),
            include_str!("../../../../apps/djcraft/src/print.rs"),
        ];
        let mut missing = Vec::new();
        for src in sources {
            for marker in ["tl!(\"", "fmt(\"", "trn(\""] {
                for (at, _) in src.match_indices(marker) {
                    let rest = &src[at + marker.len()..];
                    let mut s = String::new();
                    let mut chars = rest.chars();
                    while let Some(c) = chars.next() {
                        match c {
                            '"' => break,
                            '\\' => match chars.next() {
                                Some('n') => s.push('\n'),
                                Some(o) => s.push(o),
                                None => break,
                            },
                            c => s.push(c),
                        }
                    }
                    let found = if marker == "trn(\"" { cat.plural(&s).is_some() } else { cat.get(&s).is_some() };
                    if !found {
                        missing.push(s);
                    }
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "add to uk.tsv: {missing:#?}");
    }

    #[test]
    fn language_choice() {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(pick_language(&v(&["uk-UA", "en-US"]), None), "uk");
        assert_eq!(pick_language(&v(&["en-US"]), Some("uk-UA")), "uk");
        assert_eq!(pick_language(&v(&["en-GB"]), Some("de-DE")), "en");
        assert_eq!(pick_language(&v(&["de-DE"]), Some("pl-PL")), "en");
        assert_eq!(pick_language(&[], Some("uk_UA.UTF-8")), "uk");
    }

    #[test]
    fn ukrainian_plurals() {
        let forms: Vec<usize> = [1, 2, 5, 11, 21, 22, 25, 111].iter().map(|&n| plural_ukrainian(n)).collect();
        assert_eq!(forms, [0, 1, 2, 2, 0, 1, 2, 2]);
    }

    #[test]
    fn fill_replaces_named_placeholders() {
        assert_eq!(fill("{a} з {b}", &[("a", &3), ("b", &10)]), "3 з 10");
    }
}
