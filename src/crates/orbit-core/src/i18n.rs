//! Interface translations. English text is the key, so pages and code keep reading as plain English and
//! anything missing simply stays English. `{x}` marks a part that changes. Ported from `i18n.ts`; the tables
//! in `data/i18n/` are generated from it by `scripts/gen-i18n.mjs`.
use crate::system::System;
use regex::Regex;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiLang {
    En,
    Fr,
    Es,
    De,
    Ar,
    Fa,
    Tr,
    Zh,
    Ru,
}

pub const UI_LANGS: [(&str, &str); 9] = [
    ("en", "English"),
    ("fr", "Français"),
    ("es", "Español"),
    ("de", "Deutsch"),
    ("ar", "العربية"),
    ("fa", "فارسی"),
    ("tr", "Türkçe"),
    ("zh", "简体中文"),
    ("ru", "Русский"),
];

impl UiLang {
    pub fn code(self) -> &'static str {
        match self {
            UiLang::En => "en",
            UiLang::Fr => "fr",
            UiLang::Es => "es",
            UiLang::De => "de",
            UiLang::Ar => "ar",
            UiLang::Fa => "fa",
            UiLang::Tr => "tr",
            UiLang::Zh => "zh",
            UiLang::Ru => "ru",
        }
    }

    pub fn parse(code: &str) -> Option<UiLang> {
        Some(match code {
            "en" => UiLang::En,
            "fr" => UiLang::Fr,
            "es" => UiLang::Es,
            "de" => UiLang::De,
            "ar" => UiLang::Ar,
            "fa" => UiLang::Fa,
            "tr" => UiLang::Tr,
            "zh" => UiLang::Zh,
            "ru" => UiLang::Ru,
            _ => return None,
        })
    }

    pub fn is_rtl(self) -> bool {
        matches!(self, UiLang::Ar | UiLang::Fa)
    }
}

/// Maps a Windows locale such as "fr-FR" or "ar-SA" to a supported interface language; English otherwise.
pub fn locale_to_ui_lang(locale: &str) -> UiLang {
    let base = locale.to_lowercase();
    let base = base.split(['-', '_']).next().unwrap_or("");
    UiLang::parse(base).unwrap_or(UiLang::En)
}

pub fn resolve_ui_lang(setting: &str, locale: &str) -> UiLang {
    UiLang::parse(setting).unwrap_or_else(|| locale_to_ui_lang(locale))
}

#[derive(Deserialize)]
struct RawPattern {
    src: String,
    to: String,
    slots: Vec<String>,
}

#[derive(Deserialize)]
struct Raw {
    exact: Vec<(String, String)>,
    patterns: Vec<RawPattern>,
}

struct Pattern {
    re: Regex,
    to: String,
    slots: Vec<String>,
}

struct Table {
    exact: HashMap<String, String>,
    patterns: Vec<Pattern>,
}

/// The interface strings for a language as plain JSON, for the page-side translator. The base tables are worded for Windows;
/// `data/i18n/linux.json` and `mac.json` swap the strings that name Windows, its keys or its parts. The UI files stay the same.
pub fn table_json(lang: UiLang) -> &'static str {
    table_json_for(lang, System::HERE)
}

const LANGS: [UiLang; 9] = [
    UiLang::En,
    UiLang::Fr,
    UiLang::Es,
    UiLang::De,
    UiLang::Ar,
    UiLang::Fa,
    UiLang::Tr,
    UiLang::Zh,
    UiLang::Ru,
];

pub fn table_json_for(lang: UiLang, system: System) -> &'static str {
    static LINUX: OnceLock<HashMap<UiLang, String>> = OnceLock::new();
    static MAC: OnceLock<HashMap<UiLang, String>> = OnceLock::new();
    let (tables, wording) = match system {
        System::Windows => return base_json(lang),
        System::Linux => (&LINUX, include_str!("../../../../data/i18n/linux.json")),
        System::Mac => (&MAC, include_str!("../../../../data/i18n/mac.json")),
    };
    &tables.get_or_init(|| {
        let wording: Wording = serde_json::from_str(wording).expect("system wording");
        LANGS
            .into_iter()
            .map(|l| (l, with_wording(base_json(l), &wording, l)))
            .collect()
    })[&lang]
}

/// Per language, the English text and what this system shows for it.
type Wording = HashMap<String, Vec<(String, String)>>;

/// Replaces (or, where the table has none, adds) every entry the system's file lists for this language. `{x}` in the English
/// text marks a part that changes, so that entry is a pattern.
fn with_wording(base: &str, wording: &Wording, lang: UiLang) -> String {
    let mut v: serde_json::Value = serde_json::from_str(base).expect("i18n table");
    for (from, to) in wording.get(lang.code()).into_iter().flatten() {
        let (src, slots) = pattern_src(from);
        let (list, key, new) = if slots.is_empty() {
            ("exact", from.clone(), serde_json::json!([from, to]))
        } else {
            let new = serde_json::json!({"src": src, "to": to, "slots": slots});
            ("patterns", src, new)
        };
        let list = v[list].as_array_mut().expect("i18n list");
        let old = list
            .iter_mut()
            .find(|e| e.get(0).or_else(|| e.get("src")) == Some(&key.as_str().into()));
        match old {
            Some(e) => *e = new,
            None => list.push(new),
        }
    }
    v.to_string()
}

/// "{n} saved" as the tables write a pattern ("^(.+?) saved$"), with the names of its parts.
fn pattern_src(text: &str) -> (String, Vec<String>) {
    let (mut src, mut slots, mut rest) = (String::from("^"), vec![], text);
    while let Some(c) = rest.chars().next() {
        if let Some((name, after)) = rest.strip_prefix('{').and_then(|r| r.split_once('}')) {
            src.push_str("(.+?)");
            slots.push(name.to_string());
            rest = after;
            continue;
        }
        if r".*+?^$()[]{}|\".contains(c) {
            src.push('\\');
        }
        src.push(c);
        rest = &rest[c.len_utf8()..];
    }
    src.push('$');
    (src, slots)
}

fn base_json(lang: UiLang) -> &'static str {
    match lang {
        UiLang::En => r#"{"exact":[],"patterns":[]}"#,
        UiLang::Fr => include_str!("../../../../data/i18n/fr.json"),
        UiLang::Es => include_str!("../../../../data/i18n/es.json"),
        UiLang::De => include_str!("../../../../data/i18n/de.json"),
        UiLang::Ar => include_str!("../../../../data/i18n/ar.json"),
        UiLang::Fa => include_str!("../../../../data/i18n/fa.json"),
        UiLang::Tr => include_str!("../../../../data/i18n/tr.json"),
        UiLang::Zh => include_str!("../../../../data/i18n/zh.json"),
        UiLang::Ru => include_str!("../../../../data/i18n/ru.json"),
    }
}

fn build(lang: UiLang, system: System) -> Table {
    let raw: Raw = serde_json::from_str(table_json_for(lang, system)).expect("i18n table");
    Table {
        exact: raw.exact.into_iter().collect(),
        patterns: raw
            .patterns
            .into_iter()
            .map(|p| Pattern {
                re: Regex::new(&format!("(?s){}", p.src)).expect("i18n pattern"),
                to: p.to,
                slots: p.slots,
            })
            .collect(),
    }
}

fn table(lang: UiLang) -> &'static Table {
    static T: OnceLock<HashMap<UiLang, Table>> = OnceLock::new();
    &T.get_or_init(|| {
        LANGS
            .into_iter()
            .map(|l| (l, build(l, System::HERE)))
            .collect()
    })[&lang]
}

/// Translates one English string. Unknown text comes back unchanged. `{x}` parts are translated too when they are known words.
pub fn tr(lang: UiLang, text: &str, vars: &[(&str, &str)]) -> String {
    // English is the key itself; only the Mac words some of it differently.
    if lang == UiLang::En && System::HERE != System::Mac {
        return fill(text.to_string(), vars);
    }
    tr_in(table(lang), text, vars)
}

fn fill(mut s: String, vars: &[(&str, &str)]) -> String {
    for (k, v) in vars {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

fn tr_in(t: &Table, text: &str, vars: &[(&str, &str)]) -> String {
    let trimmed = text.trim();
    if let Some(hit) = t.exact.get(trimmed) {
        return fill(text.replacen(trimmed, hit, 1), vars);
    }
    for p in &t.patterns {
        let Some(m) = p.re.captures(trimmed) else {
            continue;
        };
        let mut out = p.to.clone();
        for (i, name) in p.slots.iter().enumerate() {
            let got = tr_in(t, m.get(i + 1).map(|g| g.as_str()).unwrap_or(""), &[]);
            out = out.replace(&format!("{{{name}}}"), &got);
        }
        return fill(text.replacen(trimmed, &out, 1), vars);
    }
    fill(text.to_string(), vars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_is_unchanged_but_fills_variables() {
        assert_eq!(
            tr(UiLang::En, "Hello {name}", &[("name", "Ana")]),
            "Hello Ana"
        );
    }

    #[test]
    fn exact_strings_translate_and_keep_surrounding_space() {
        assert_eq!(tr(UiLang::Fr, "General", &[]), "Général");
        assert_eq!(tr(UiLang::Fr, " General ", &[]), " Général ");
        assert_eq!(tr(UiLang::De, "About", &[]), "Info");
    }

    #[test]
    fn unknown_text_stays_english() {
        assert_eq!(
            tr(UiLang::Ar, "No such string anywhere", &[]),
            "No such string anywhere"
        );
    }

    #[test]
    fn patterns_translate_with_slots() {
        // "Restart to install Orbit {version}" is one of Orbit's pattern rows.
        let fr = tr(UiLang::Fr, "Restart to install Orbit 1.2.3", &[]);
        assert_ne!(fr, "Restart to install Orbit 1.2.3");
        assert!(fr.contains("1.2.3"));
    }

    #[test]
    fn every_language_loads_with_the_same_size_tables() {
        for l in [UiLang::Fr, UiLang::Es, UiLang::De, UiLang::Ar] {
            let t = build(l, System::Windows); // linux.json and mac.json add entries of their own
            assert_eq!(t.exact.len(), 389, "{:?}", l);
            assert_eq!(t.patterns.len(), 31, "{:?}", l);
        }
    }

    #[test]
    fn persian_table_covers_all_base_keys_and_extras() {
        let ar = build(UiLang::Ar, System::Windows);
        let fa = build(UiLang::Fa, System::Windows);
        assert_eq!(fa.exact.len(), 409);
        assert_eq!(fa.patterns.len(), 31);
        for key in ar.exact.keys() {
            assert!(fa.exact.contains_key(key), "missing base key in fa: {key}");
        }
        assert_eq!(tr(UiLang::Fa, "Translate", &[]), "ترجمه");
        assert_eq!(
            tr(UiLang::Fa, "Interface language", &[]),
            "زبان رابط کاربری"
        );
        assert_eq!(tr(UiLang::Fa, "Action menu", &[]), "منوی اقدام‌ها");
        let restart = tr(UiLang::Fa, "Restart to install Orbit 1.2.3", &[]);
        assert_ne!(restart, "Restart to install Orbit 1.2.3");
        assert!(restart.contains("1.2.3"));
    }

    #[test]
    fn turkish_covers_the_interface_and_preserves_variables() {
        let lang = UiLang::Tr;
        assert_eq!(resolve_ui_lang("system", "tr-TR"), lang);
        assert_eq!(resolve_ui_lang("tr", "en-US"), lang);
        assert!(!lang.is_rtl());
        assert!(UI_LANGS.contains(&(lang.code(), "Türkçe")));
        for key in table(UiLang::Fa).exact.keys() {
            assert!(table(lang).exact.contains_key(key), "missing tr key: {key}");
        }
        assert_eq!(tr(lang, "Translate", &[]), "Çevir");
        assert_eq!(tr(lang, "2 of 4 used", &[]), "Kullanılan işlem sayısı: 2/4");
    }

    #[test]
    fn chinese_covers_the_interface_and_preserves_variables() {
        let lang = UiLang::Zh;
        assert_eq!(resolve_ui_lang("system", "zh-CN"), lang);
        assert_eq!(resolve_ui_lang("zh", "en-US"), lang);
        assert!(!lang.is_rtl());
        assert!(UI_LANGS.contains(&(lang.code(), "简体中文")));
        assert_eq!(build(lang, System::Windows).exact.len(), 409);
        for key in table(UiLang::Fa).exact.keys() {
            assert!(table(lang).exact.contains_key(key), "missing zh key: {key}");
        }
        assert_eq!(tr(lang, "Translate", &[]), "翻译");
        assert_eq!(tr(lang, "2 of 4 used", &[]), "已使用 2/4");
        assert_eq!(
            tr(lang, "Restart to install Orbit 1.2.3", &[]),
            "重启以安装 Orbit 1.2.3"
        );
    }

    #[test]
    fn russian_covers_the_interface_and_the_messages() {
        let lang = UiLang::Ru;
        assert_eq!(resolve_ui_lang("system", "ru-RU"), lang);
        assert_eq!(resolve_ui_lang("ru", "en-US"), lang);
        assert!(!lang.is_rtl());
        assert!(UI_LANGS.contains(&(lang.code(), "Русский")));
        let t = build(lang, System::Windows);
        for key in build(UiLang::Fa, System::Windows).exact.keys() {
            assert!(t.exact.contains_key(key), "missing ru key: {key}");
        }
        for system in [System::Windows, System::Linux, System::Mac] {
            for s in shown(lang, system) {
                assert!(
                    s.chars().any(|c| ('а'..='я').contains(&c)) || s == "ОК",
                    "not Russian: {s}"
                );
                assert!(
                    !(system == System::Mac && s.contains("этом ПК")) || s.contains("WebView2"),
                    "{s}"
                );
            }
        }
        let ru = |text: &str| tr_in(&t, text, &[]);
        assert_eq!(ru("Translate"), "Перевести");
        assert_eq!(ru("2 of 4 used"), "Занято 2 из 4");
        assert_eq!(
            ru("Restart to install Orbit 1.2.3"),
            "Перезапустить и установить Orbit 1.2.3"
        );
        // A message inside a message is translated too.
        assert_eq!(
            ru("Not saved: The two shortcuts must be different."),
            "Не сохранено: Два сочетания не должны совпадать."
        );
    }

    /// Every error a save in Settings can answer with: the page shows it after "Not saved:".
    #[test]
    fn russian_has_every_settings_error() {
        let src = include_str!("settings.rs")
            .split("mod tests {")
            .next()
            .unwrap();
        let said = Regex::new(r#"(?s)(?:Err\(|\|_\| |format!\(\s*)"([A-Z][^"]+\.)""#).unwrap();
        let t = build(UiLang::Ru, System::Windows);
        let slot = Regex::new(r"\{[^}]*\}").unwrap();
        let mut n = 0;
        for c in said.captures_iter(src) {
            let said = c[1].replace("{MAX_SUB_TOTAL}", "24");
            let said = said.replace("{MAX_SUB_ACTIONS}", "6");
            let text = slot.replace_all(&said, "A, B or C");
            assert_ne!(tr_in(&t, &text, &[]), text, "no Russian for it");
            n += 1;
        }
        assert!(n > 40, "only {n} messages found");
    }

    #[test]
    fn russian_has_every_computer_control_step_and_provider() {
        use crate::agent::{describe, AgentAction as A, Step};
        let t = build(UiLang::Ru, System::Windows);
        let click = |right, double| A::Click {
            x: 1.0,
            y: 1.0,
            right,
            double,
        };
        let acts = [
            click(false, false),
            click(true, false),
            click(false, true),
            A::Type { text: "42".into() },
            A::Key { combo: "f5".into() },
            A::Scroll { amount: 3 },
            A::Scroll { amount: -3 },
            A::OpenApp { name: "1C".into() },
            A::OpenUrl {
                url: "https://ya.ru".into(),
            },
        ];
        let english = Regex::new("[A-Za-z]{4,}").unwrap();
        for action in acts {
            for (say, risky) in [("", false), ("", true), ("Шаг", false), ("Шаг", true)] {
                let say = say.to_string();
                let said = describe(&Step {
                    action: action.clone(),
                    say,
                    risky,
                });
                let ru = tr_in(&t, &said, &[]).replace("https", "");
                assert!(!english.is_match(&ru), "{said} -> {ru}");
            }
        }
        for p in crate::settings::PROVIDERS {
            assert!(!tr_in(&t, p.label, &[]).contains("local"), "{}", p.label);
        }
        assert_ne!(
            tr(
                UiLang::Ru,
                "This is how Orbit will read your text aloud.",
                &[]
            ),
            "This is how Orbit will read your text aloud."
        );
    }

    #[test]
    fn locales_map_to_languages() {
        assert_eq!(locale_to_ui_lang("fr-FR"), UiLang::Fr);
        assert_eq!(locale_to_ui_lang("ar_SA"), UiLang::Ar);
        assert_eq!(locale_to_ui_lang("fa-IR"), UiLang::Fa);
        assert_eq!(locale_to_ui_lang("fa_AF"), UiLang::Fa);
        assert_eq!(locale_to_ui_lang("ja-JP"), UiLang::En);
        assert_eq!(locale_to_ui_lang(""), UiLang::En);
        assert_eq!(resolve_ui_lang("de", "fr-FR"), UiLang::De);
        assert_eq!(resolve_ui_lang("fa", "en-US"), UiLang::Fa);
        assert_eq!(resolve_ui_lang("system", "es-ES"), UiLang::Es);
        assert_eq!(resolve_ui_lang("system", "fa-IR"), UiLang::Fa);
    }

    #[test]
    fn arabic_and_persian_are_rtl() {
        assert!(UiLang::Ar.is_rtl());
        assert!(UiLang::Fa.is_rtl());
        assert!(!UiLang::Fr.is_rtl());
    }

    /// Every text a table shows: the exact entries and the patterns.
    fn shown(l: UiLang, system: System) -> Vec<String> {
        let t = build(l, system);
        let patterns = t.patterns.into_iter().map(|p| p.to);
        t.exact.into_values().chain(patterns).collect()
    }

    #[test]
    fn linux_and_the_mac_never_name_windows_in_any_language() {
        for system in [System::Linux, System::Mac] {
            for l in LANGS {
                for s in shown(l, system) {
                    let names = ["Windows", "ويندوز", "ویندوز"];
                    assert!(!names.iter().any(|w| s.contains(w)), "{l:?} {s}");
                }
                assert_ne!(
                    build(l, system).exact["Start with Windows"],
                    "Start with Windows"
                );
            }
        }
        // Windows keeps its own wording.
        assert!(table_json_for(UiLang::Fr, System::Windows).contains("Démarrer avec Windows"));
    }

    #[test]
    fn the_mac_shows_its_own_key_names_in_every_language() {
        let pc = Regex::new(r"Ctrl|Strg|Alt ?\+|Win\+|\bPC\b|Notepad|keyring").unwrap();
        for l in LANGS {
            for s in shown(l, System::Mac) {
                assert!(!pc.is_match(&s), "{l:?} {s}");
            }
        }
        // Every English text with a PC word in it is covered, so English on the Mac has none left either.
        let en = build(UiLang::En, System::Mac);
        for key in build(UiLang::Fa, System::Windows).exact.keys() {
            assert!(
                !pc.is_match(key) || en.exact.contains_key(key),
                "missing in mac.json: {key}"
            );
        }
    }

    #[test]
    fn mac_wording_has_the_same_entries_in_every_language() {
        let mac: Wording =
            serde_json::from_str(include_str!("../../../../data/i18n/mac.json")).unwrap();
        let keys = |l: UiLang| -> Vec<&String> { mac[l.code()].iter().map(|e| &e.0).collect() };
        for l in LANGS {
            assert_eq!(keys(l), keys(UiLang::En), "{l:?}");
            // A pattern written differently from the base table would be added behind it and never match.
            if l != UiLang::En {
                let base = build(l, System::Windows).patterns.len();
                assert_eq!(build(l, System::Mac).patterns.len(), base, "{l:?}");
            }
            for (from, to) in &mac[l.code()] {
                assert_eq!(pattern_src(from).1, pattern_src(to).1, "{l:?} {from}");
            }
            for text in crate::permission_text::ALL {
                let same = tr_in(&build(l, System::Mac), text, &[]) == text;
                assert_eq!(same, l == UiLang::En, "{l:?} {text}");
            }
        }
    }

    #[test]
    fn english_on_the_mac_goes_through_the_table() {
        let en = build(UiLang::En, System::Mac);
        assert_eq!(tr_in(&en, "3 saved on this PC", &[]), "3 saved on this Mac");
        assert_eq!(
            tr_in(
                &en,
                "Select text first, then hold {key} and say \"make this shorter\" or \"translate it\". Orbit works on your selection, and Ctrl+Alt+V pastes the answer over it. Turn on Read voice answers aloud in Settings to hear the answer too.",
                &[("key", "Control+Option+M")]
            ),
            "Select text first, then hold Control+Option+M and say \"make this shorter\" or \"translate it\". Orbit works on your selection, and Control+Option+V pastes the answer over it. Turn on Read voice answers aloud in Settings to hear the answer too."
        );
        assert_eq!(tr_in(&en, "Hello {name}", &[("name", "Ana")]), "Hello Ana");
    }
}
