//! Langues de l'interface : français (langue dans laquelle les textes sont écrits), anglais et
//! chinois simplifié. Les dictionnaires `i18n/en.json` et `i18n/zh.json` associent chaque texte
//! français à sa traduction ; un texte absent reste en français. Une clé contenant `{}` est un
//! modèle (le texte variable y est repris par `{0}`, `{1}`… ou `{}` dans l'ordre).

use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

const EN_JSON: &str = include_str!("../i18n/en.json");
const ZH_JSON: &str = include_str!("../i18n/zh.json");
/// Moteur de traduction des pages de l'interface (remplace les textes à l'affichage).
pub const RUNTIME_JS: &str = include_str!("../i18n/i18n.js");

static LANG: AtomicU8 = AtomicU8::new(0);
static DEBUG: AtomicU8 = AtomicU8::new(0);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Fr,
    En,
    Zh,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Fr => "fr",
            Lang::En => "en",
            Lang::Zh => "zh",
        }
    }

    /// Langue cible des traductions (pages, sous-titres, scans) pour Google Traduction.
    pub fn google(self) -> &'static str {
        match self {
            Lang::Fr => "fr",
            Lang::En => "en",
            Lang::Zh => "zh-CN",
        }
    }
}

/// « auto » suit la langue du système : français, chinois, sinon anglais.
pub fn resolve(setting: &str, system: &str) -> Lang {
    let pick = |s: &str| {
        let s = s.trim().to_ascii_lowercase();
        if s.starts_with("fr") {
            Some(Lang::Fr)
        } else if s.starts_with("zh") {
            Some(Lang::Zh)
        } else if s.starts_with("en") {
            Some(Lang::En)
        } else {
            None
        }
    };
    match setting {
        "fr" | "en" | "zh" => pick(setting).unwrap_or(Lang::Fr),
        _ => pick(system).unwrap_or(if system.trim().is_empty() { Lang::Fr } else { Lang::En }),
    }
}

pub fn set(l: Lang) {
    LANG.store(l as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Zh,
        _ => Lang::Fr,
    }
}

/// Signale dans le journal les textes restés en français (pour compléter les dictionnaires).
pub fn set_debug(on: bool) {
    DEBUG.store(on as u8, Ordering::Relaxed);
}

fn parse(json: &str) -> HashMap<String, String> {
    serde_json::from_str::<HashMap<String, String>>(json).unwrap_or_default()
}

fn dict(l: Lang) -> &'static HashMap<String, String> {
    static EN: OnceLock<HashMap<String, String>> = OnceLock::new();
    static ZH: OnceLock<HashMap<String, String>> = OnceLock::new();
    static FR: OnceLock<HashMap<String, String>> = OnceLock::new();
    match l {
        Lang::En => EN.get_or_init(|| parse(EN_JSON)),
        Lang::Zh => ZH.get_or_init(|| parse(ZH_JSON)),
        Lang::Fr => FR.get_or_init(HashMap::new),
    }
}

/// Le dictionnaire brut (JSON) d'une langue, pour l'appli Android et les pages.
pub fn dict_json(l: Lang) -> &'static str {
    match l {
        Lang::En => EN_JSON,
        Lang::Zh => ZH_JSON,
        Lang::Fr => "{}",
    }
}

fn fill(tpl: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(tpl.len() + 16);
    let mut next = 0;
    let b = tpl.as_bytes();
    let mut i = 0;
    while i < tpl.len() {
        if b[i] == b'{' {
            if let Some(end) = tpl[i..].find('}') {
                let inner = &tpl[i + 1..i + end];
                if inner.is_empty() {
                    out.push_str(args.get(next).map(String::as_str).unwrap_or(""));
                    next += 1;
                    i += end + 1;
                    continue;
                }
                if let Ok(n) = inner.parse::<usize>() {
                    out.push_str(args.get(n).map(String::as_str).unwrap_or(""));
                    i += end + 1;
                    continue;
                }
            }
        }
        let c = tpl[i..].chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Les clés des dictionnaires ont leurs espaces normalisés (retours à la ligne compris).
fn lookup(s: &str) -> Option<&'static String> {
    let d = dict(current());
    d.get(s).or_else(|| {
        let k = s.split_whitespace().collect::<Vec<_>>().join(" ");
        d.get(&k)
    })
}

/// Traduit un texte (le texte français lui-même s'il n'est pas dans le dictionnaire).
pub fn tr(s: &str) -> String {
    if current() == Lang::Fr {
        return s.to_string();
    }
    match lookup(s) {
        Some(t) => t.clone(),
        None => s.to_string(),
    }
}

/// Traduit un modèle avec ses valeurs : `trf("Téléchargement terminé : {}", &[&nom])`.
pub fn trf(s: &str, args: &[&dyn Display]) -> String {
    let a: Vec<String> = args.iter().map(|x| x.to_string()).collect();
    match lookup(s) {
        Some(t) => fill(t, &a),
        None => fill(s, &a),
    }
}

/// Ajoute le moteur de traduction et le dictionnaire au début d'une page de l'interface.
pub fn page(html: &str) -> String {
    let l = current();
    if l == Lang::Fr {
        return html.to_string();
    }
    let data = format!(
        r#"{{"lang":"{}","debug":{},"d":{}}}"#,
        l.code(),
        DEBUG.load(Ordering::Relaxed) == 1,
        dict_json(l)
    );
    let inject = format!("<script>window.__L={};\n{}</script>", data.replace("</", "<\\/"), RUNTIME_JS);
    // après les balises <meta> (le jeu de caractères doit rester au début de la page)
    match html.find("</head>") {
        Some(i) => format!("{}{}{}", &html[..i], inject, &html[i..]),
        None => format!("{inject}{html}"),
    }
}

/// Dictionnaire à joindre aux scripts posés dans les pages web (mode lecture, scans…) : seulement
/// les clés données, pour ne pas alourdir chaque page.
pub fn subset_json(keys: &[&str]) -> String {
    let d = dict(current());
    let m: serde_json::Map<String, Value> = keys.iter().filter_map(|k| d.get(*k).map(|v| (k.to_string(), Value::String(v.clone())))).collect();
    Value::Object(m).to_string()
}

/// Script posé dans les pages web (mode lecture, scans…) : ses textes sont écrits `_t('…')` ;
/// `__I18N__` est remplacé par la traduction de ces textes seulement (objet vide en français).
pub fn localize_script(js: &str) -> String {
    if !js.contains("__I18N__") {
        return js.to_string();
    }
    let mut keys: Vec<String> = Vec::new();
    if current() != Lang::Fr {
        let b = js.as_bytes();
        let mut i = 0;
        while let Some(p) = js[i..].find("_t(") {
            let start = i + p + 3;
            i = start;
            let Some(&q) = b.get(start) else { break };
            if q != b'\'' && q != b'"' {
                continue;
            }
            let mut k = String::new();
            let mut j = start + 1;
            while j < b.len() && b[j] != q {
                if b[j] == b'\\' && j + 1 < b.len() {
                    j += 1;
                }
                let c = js[j..].chars().next().unwrap_or(' ');
                k.push(c);
                j += c.len_utf8();
            }
            keys.push(k);
            i = j.min(js.len());
        }
    }
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    js.replace("__I18N__", &subset_json(&refs).replace("</", "<\\/")).replace("__LANG__", current().code())
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn langue_et_modeles() {
        assert_eq!(resolve("auto", "fr-FR"), Lang::Fr);
        assert_eq!(resolve("auto", "zh_CN.UTF-8"), Lang::Zh);
        assert_eq!(resolve("auto", "de-DE"), Lang::En);
        assert_eq!(resolve("auto", ""), Lang::Fr);
        assert_eq!(resolve("en", "fr-FR"), Lang::En);
        assert_eq!(fill("{1} et {0}", &["a".into(), "b".into()]), "b et a");
        assert_eq!(fill("{} puis {}", &["a".into(), "b".into()]), "a puis b");
        assert_eq!(fill("x {y} z", &[]), "x {y} z");
        set(Lang::Fr);
        assert_eq!(localize_script("const D = __I18N__; _t('Quitter')"), "const D = {}; _t('Quitter')");
    }

    #[test]
    fn dictionnaires_valides() {
        for l in [Lang::En, Lang::Zh] {
            let d: HashMap<String, String> = serde_json::from_str(dict_json(l)).expect("dictionnaire JSON valide");
            for (k, v) in &d {
                // une traduction ne peut pas demander plus de valeurs que la clé n'en a
                let n = k.matches("{}").count();
                for i in 0..10 {
                    if v.contains(&format!("{{{i}}}")) {
                        assert!(i < n, "{k} → {v} : {{{i}}} sans valeur");
                    }
                }
                assert!(v.matches("{}").count() <= n, "{k} → {v}");
                assert!(!v.trim().is_empty(), "traduction vide : {k}");
            }
        }
    }
}
