//! Contrôle de sécurité passif des sites : on n'envoie rien au site, on analyse ce qu'il montre déjà
//! (bibliothèques périmées avec failles connues, erreurs de base de données affichées,
//! mots de passe envoyés sans chiffrement, logiciels serveur en fin de vie…).

use serde::Serialize;

/// Script injecté dans la page après son chargement (lecture seule).
pub const SECURITY_JS: &str = include_str!("../assets/security.js");
use serde_json::Value;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Finding {
    /// 0 information, 1 faible, 2 moyen, 3 élevé
    pub level: u8,
    pub title: String,
    pub detail: String,
}

fn f(level: u8, title: impl Into<String>, detail: impl Into<String>) -> Finding {
    Finding { level, title: title.into(), detail: detail.into() }
}

pub fn parse_version(v: &str) -> Vec<u32> {
    v.split(|c: char| c == '.' || c == '-' || c == '_')
        .map_while(|p| {
            let d: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
            d.parse().ok()
        })
        .collect()
}

/// a < b (versions numériques, « 3.4 » = « 3.4.0 »)
pub fn lt(a: &str, b: &str) -> bool {
    let (x, y) = (parse_version(a), parse_version(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if p != q {
            return p < q;
        }
    }
    false
}

/// Failles connues des bibliothèques JavaScript côté navigateur : (nom, version minimale requise
/// [début de branche, correctif], niveau, description). Sources : avis CVE publics (NVD / GitHub Advisory).
struct Vuln {
    lib: &'static str,
    /// branche concernée (préfixe de version, "" = toutes)
    branch: &'static str,
    fixed: &'static str,
    level: u8,
    what: &'static str,
}

const VULNS: &[Vuln] = &[
    Vuln { lib: "jquery", branch: "", fixed: "1.9.0", level: 2, what: "CVE-2012-6708 : injection de code (XSS) via les sélecteurs" },
    Vuln { lib: "jquery", branch: "", fixed: "3.0.0", level: 2, what: "CVE-2015-9251 : XSS via les requêtes vers d'autres domaines" },
    Vuln { lib: "jquery", branch: "", fixed: "3.4.0", level: 2, what: "CVE-2019-11358 : pollution de prototype ($.extend)" },
    Vuln { lib: "jquery", branch: "", fixed: "3.5.0", level: 2, what: "CVE-2020-11022 / CVE-2020-11023 : XSS lors de l'insertion de HTML" },
    Vuln { lib: "jquery-ui", branch: "", fixed: "1.12.0", level: 2, what: "CVE-2016-7103 : XSS dans les boîtes de dialogue" },
    Vuln { lib: "jquery-ui", branch: "", fixed: "1.13.0", level: 2, what: "CVE-2021-41182 / 41183 / 41184 : XSS" },
    Vuln { lib: "jquery-ui", branch: "", fixed: "1.13.2", level: 2, what: "CVE-2022-31160 : XSS (cases à cocher)" },
    Vuln { lib: "bootstrap", branch: "3.", fixed: "3.4.0", level: 2, what: "CVE-2018-14040 / 14041 / 14042 : XSS" },
    Vuln { lib: "bootstrap", branch: "3.", fixed: "3.4.1", level: 2, what: "CVE-2019-8331 : XSS (infobulles)" },
    Vuln { lib: "bootstrap", branch: "4.", fixed: "4.1.2", level: 2, what: "CVE-2018-14040 / 14042 : XSS" },
    Vuln { lib: "bootstrap", branch: "4.", fixed: "4.3.1", level: 2, what: "CVE-2019-8331 : XSS (infobulles)" },
    Vuln { lib: "lodash", branch: "", fixed: "4.17.12", level: 2, what: "CVE-2019-10744 : pollution de prototype" },
    Vuln { lib: "lodash", branch: "", fixed: "4.17.19", level: 2, what: "CVE-2020-8203 : pollution de prototype" },
    Vuln { lib: "lodash", branch: "", fixed: "4.17.21", level: 2, what: "CVE-2021-23337 : injection de code (_.template)" },
    Vuln { lib: "underscore", branch: "", fixed: "1.12.1", level: 2, what: "CVE-2021-23358 : injection de code (_.template)" },
    Vuln { lib: "moment", branch: "", fixed: "2.29.4", level: 1, what: "CVE-2022-31129 : blocage par expression régulière (ReDoS)" },
    Vuln { lib: "handlebars", branch: "", fixed: "4.3.0", level: 2, what: "CVE-2019-19919 : pollution de prototype" },
    Vuln { lib: "handlebars", branch: "", fixed: "4.7.7", level: 2, what: "CVE-2021-23369 / 23383 : exécution de code" },
    Vuln { lib: "dompurify", branch: "", fixed: "2.0.17", level: 2, what: "CVE-2020-26870 : contournement du filtre (mXSS)" },
    Vuln { lib: "dompurify", branch: "2.", fixed: "2.5.4", level: 2, what: "CVE-2024-45801 : contournement du filtre" },
    Vuln { lib: "dompurify", branch: "3.", fixed: "3.1.3", level: 2, what: "CVE-2024-45801 : contournement du filtre" },
    Vuln { lib: "knockout", branch: "", fixed: "3.5.0", level: 2, what: "CVE-2019-14862 : XSS" },
];

/// Bibliothèques abandonnées : (nom, branche, explication)
const EOL_LIBS: &[(&str, &str, &str)] = &[
    ("angularjs", "1.", "AngularJS n'est plus maintenu depuis janvier 2022 : ses failles ne sont plus corrigées"),
    ("vue", "2.", "Vue 2 n'est plus maintenu depuis le 31 décembre 2023"),
    ("ckeditor", "4.", "CKEditor 4 n'est plus maintenu gratuitement depuis juin 2023"),
    ("tinymce", "5.", "TinyMCE 5 n'est plus maintenu depuis avril 2023"),
    ("tinymce", "4.", "TinyMCE 4 n'est plus maintenu"),
    ("prototype", "", "Prototype.js n'est plus maintenu depuis 2015"),
];

fn lib_label(n: &str) -> &str {
    match n {
        "jquery" => "jQuery",
        "jquery-ui" => "jQuery UI",
        "bootstrap" => "Bootstrap",
        "angularjs" => "AngularJS",
        "lodash" => "Lodash",
        "underscore" => "Underscore",
        "moment" => "Moment.js",
        "handlebars" => "Handlebars",
        "dompurify" => "DOMPurify",
        "vue" => "Vue",
        "knockout" => "Knockout",
        "prototype" => "Prototype.js",
        "ckeditor" => "CKEditor",
        "tinymce" => "TinyMCE",
        x => x,
    }
}

fn check_lib(name: &str, version: &str, out: &mut Vec<Finding>) {
    let mut cves: Vec<&str> = Vec::new();
    let mut level = 0u8;
    let mut need = String::new();
    for v in VULNS.iter().filter(|v| v.lib == name) {
        if !v.branch.is_empty() && !version.starts_with(v.branch) {
            continue;
        }
        if lt(version, v.fixed) {
            cves.push(v.what);
            level = level.max(v.level);
            if need.is_empty() || lt(&need, v.fixed) {
                need = v.fixed.to_string();
            }
        }
    }
    if !cves.is_empty() {
        out.push(f(
            level,
            format!("{} {version} : {} faille(s) connue(s)", lib_label(name), cves.len()),
            format!("Corrigé à partir de la version {need}. {}", cves.join(" ; ")),
        ));
    }
    for (lib, branch, why) in EOL_LIBS {
        if *lib == name && (branch.is_empty() || version.starts_with(branch)) {
            out.push(f(2, format!("{} {version} : bibliothèque obsolète", lib_label(name)), *why));
        }
    }
}

fn check_generator(g: &str, out: &mut Vec<Finding>) {
    let low = g.to_ascii_lowercase();
    let ver = |prefix: &str| -> Option<String> {
        let i = low.find(prefix)?;
        let rest = &g[i + prefix.len()..];
        let v: String = rest.trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        (!v.is_empty()).then_some(v)
    };
    if let Some(v) = ver("wordpress") {
        if lt(&v, "4.1") {
            out.push(f(2, format!("WordPress {v} : plus aucun correctif de sécurité"), "Les versions antérieures à 4.1 ne reçoivent plus de mises à jour de sécurité depuis fin 2022."));
        }
    }
    if let Some(v) = ver("joomla!") {
        if lt(&v, "4") {
            out.push(f(2, format!("Joomla! {v} : version en fin de vie"), "Joomla 3 et les versions antérieures ne reçoivent plus de correctifs de sécurité (fin de vie en août 2023)."));
        }
    }
    if let Some(v) = ver("drupal") {
        if lt(&v, "10") {
            out.push(f(2, format!("Drupal {v} : version en fin de vie"), "Drupal 7, 8 et 9 ne reçoivent plus de correctifs de sécurité."));
        }
    }
    if low.contains("prestashop") && ver("prestashop").map(|v| lt(&v, "1.7")).unwrap_or(false) {
        out.push(f(2, "PrestaShop 1.6 : version en fin de vie", "Cette boutique tourne sur une version qui ne reçoit plus de correctifs : prudence avec ta carte bancaire."));
    }
    if low.contains("magento 1") {
        out.push(f(2, "Magento 1 : version en fin de vie", "Magento 1 ne reçoit plus de correctifs depuis juin 2020 : prudence avec ta carte bancaire."));
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

fn check_headers(https: bool, headers: &[(String, String)], out: &mut Vec<Finding>) {
    if headers.is_empty() {
        return;
    }
    let powered = header(headers, "x-powered-by").unwrap_or("");
    let server = header(headers, "server").unwrap_or("");
    for src in [powered, server] {
        if let Some(i) = src.find("PHP/") {
            let v: String = src[i + 4..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            if !v.is_empty() && lt(&v, "8.2") {
                out.push(f(2, format!("PHP {v} : version en fin de vie"), "Le serveur utilise une version de PHP qui ne reçoit plus de correctifs de sécurité (PHP 8.1 et antérieurs)."));
                break;
            }
        }
    }
    if let Some(i) = server.find("Apache/") {
        let v: String = server[i + 7..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        if !v.is_empty() && lt(&v, "2.4") {
            out.push(f(2, format!("Apache {v} : serveur en fin de vie"), "La branche Apache 2.2 (et antérieures) n'est plus maintenue depuis 2017."));
        }
    }
    if let Some(i) = server.find("Microsoft-IIS/") {
        let v: String = server[i + 14..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        if !v.is_empty() && lt(&v, "10") {
            out.push(f(2, format!("IIS {v} : serveur en fin de vie"), "Cette version d'IIS correspond à un Windows Server qui ne reçoit plus de correctifs."));
        }
    }
    if https {
        let mut missing = Vec::new();
        if header(headers, "strict-transport-security").is_none() {
            missing.push("HSTS (forcer le chiffrement)");
        }
        let csp = header(headers, "content-security-policy").unwrap_or("");
        if csp.is_empty() {
            missing.push("CSP (limiter les scripts injectés)");
        }
        if header(headers, "x-frame-options").is_none() && !csp.contains("frame-ancestors") {
            missing.push("protection contre l'incrustation (clickjacking)");
        }
        if !missing.is_empty() {
            out.push(f(0, "En-têtes de sécurité absents", format!("Bonnes pratiques non appliquées : {}.", missing.join(", "))));
        }
    }
}

/// Analyse le rapport de la page (security.js) et les en-têtes HTTP du document.
pub fn assess(url: &str, report: &Value, headers: &[(String, String)]) -> Vec<Finding> {
    let mut out = Vec::new();
    let https = url.starts_with("https://");
    let host = crate::util::host_of(url);
    let local = host == "localhost" || host.starts_with("127.") || host.starts_with("192.168.") || host.starts_with("10.") || host.ends_with(".local") || host.ends_with(".freebox.fr");

    if report.get("pwHttp").and_then(Value::as_bool).unwrap_or(false) {
        out.push(f(3, "Mot de passe demandé sans chiffrement", "Cette page n'est pas en HTTPS : ce que tu tapes peut être lu sur le réseau (Wi-Fi public, box…). N'y saisis pas de mot de passe."));
    } else if url.starts_with("http://") && !local {
        out.push(f(1, "Connexion non chiffrée", "Le site n'utilise pas HTTPS : évite d'y saisir des informations personnelles."));
    }
    if report.get("formHttp").and_then(Value::as_bool).unwrap_or(false) {
        out.push(f(3, "Formulaire envoyé sans chiffrement", "Un formulaire de connexion ou de paiement transmet ses données en clair (http://)."));
    }
    if let Some(errs) = report.get("errors").and_then(Value::as_array) {
        for e in errs {
            let kind = e.get("kind").and_then(Value::as_str).unwrap_or("");
            let label = e.get("label").and_then(Value::as_str).unwrap_or("");
            let sample = e.get("sample").and_then(Value::as_str).unwrap_or("");
            match kind {
                "sql" => out.push(f(3, format!("Erreur de base de données affichée ({label})"), format!("Le site montre une erreur SQL : signe fréquent d'une faille d'injection SQL, qui peut exposer les données des utilisateurs. Extrait : « {sample} »"))),
                "debug" => out.push(f(3, format!("Mode débogage actif ({label})"), "Le site affiche ses informations internes : il est mal configuré et plus facile à attaquer.")),
                _ => out.push(f(2, format!("Erreur technique affichée ({label})"), format!("Le site laisse voir des détails internes (chemins, code). Extrait : « {sample} »"))),
            }
        }
    }
    if let Some(d) = report.get("debug").and_then(Value::as_str).filter(|d| !d.is_empty()) {
        out.push(f(3, format!("Mode débogage actif ({d})"), "Le site affiche ses informations internes : il est mal configuré et plus facile à attaquer."));
    }
    if report.get("phpinfo").and_then(Value::as_bool).unwrap_or(false) {
        out.push(f(3, "Configuration du serveur exposée (phpinfo)", "La page affiche toute la configuration du serveur, une mine d'informations pour un attaquant."));
    }
    if report.get("dirListing").and_then(Value::as_bool).unwrap_or(false) {
        out.push(f(1, "Liste des fichiers du serveur visible", "Le serveur affiche le contenu de ses dossiers."));
    }
    let active = report.get("mixedActive").and_then(Value::as_u64).unwrap_or(0);
    if https && active > 0 {
        out.push(f(2, "Scripts non chiffrés dans une page chiffrée", format!("{active} élément(s) actif(s) chargé(s) en http:// (RustNgo et Edge les bloquent).")));
    }
    let passive = report.get("mixedPassive").and_then(Value::as_u64).unwrap_or(0);
    if https && passive > 0 {
        out.push(f(0, "Images non chiffrées", format!("{passive} image(s) ou média(s) chargé(s) en http://.")));
    }
    if let Some(cookies) = report.get("cookies").and_then(Value::as_array) {
        let names: Vec<&str> = cookies.iter().filter_map(Value::as_str).collect();
        if !names.is_empty() {
            out.push(f(2, "Cookie de session mal protégé", format!("{} lisible par les scripts de la page (sans « HttpOnly ») : une faille XSS suffirait à voler ta session.", names.join(", "))));
        }
    }
    if let Some(libs) = report.get("libs").and_then(Value::as_array) {
        let mut seen = std::collections::HashSet::new();
        for l in libs {
            let name = l.get("name").and_then(Value::as_str).unwrap_or("");
            let version = l.get("version").and_then(Value::as_str).unwrap_or("");
            if name.is_empty() || version.is_empty() || !seen.insert(name.to_string()) {
                continue;
            }
            check_lib(name, version, &mut out);
        }
    }
    if let Some(g) = report.get("generator").and_then(Value::as_str) {
        check_generator(g, &mut out);
    }
    check_headers(https, headers, &mut out);
    out.sort_by(|a, b| b.level.cmp(&a.level));
    out
}

pub fn level_name(l: u8) -> &'static str {
    match l {
        3 => "élevé",
        2 => "moyen",
        1 => "faible",
        _ => "info",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions() {
        assert!(lt("1.12.4", "3.5.0"));
        assert!(!lt("3.5.0", "3.5"));
        assert!(lt("3.4.1", "3.5.0"));
        assert!(!lt("3.7.1", "3.5.0"));
        assert!(lt("4.17.20", "4.17.21"));
    }

    #[test]
    fn old_jquery_and_sql_error() {
        let r = json!({"libs":[{"name":"jquery","version":"1.12.4"}],"errors":[{"kind":"sql","label":"MySQL","sample":"You have an error in your SQL syntax"}],"cookies":["PHPSESSID"]});
        let h = vec![("X-Powered-By".to_string(), "PHP/7.4.33".to_string()), ("Server".to_string(), "Apache/2.2.15 (CentOS)".to_string())];
        let out = assess("https://boutique.example/produit.php?id=3", &r, &h);
        assert_eq!(out[0].level, 3);
        assert!(out[0].title.contains("base de données"));
        assert!(out.iter().any(|x| x.title.starts_with("jQuery 1.12.4") && x.detail.contains("3.5.0")));
        assert!(out.iter().any(|x| x.title.contains("PHP 7.4.33")));
        assert!(out.iter().any(|x| x.title.contains("Apache 2.2.15")));
        assert!(out.iter().any(|x| x.title.contains("Cookie de session")));
    }

    #[test]
    fn clean_site() {
        let r = json!({"libs":[{"name":"jquery","version":"3.7.1"},{"name":"bootstrap","version":"5.3.3"}]});
        let h = vec![("strict-transport-security".to_string(), "max-age=1".to_string()), ("content-security-policy".to_string(), "frame-ancestors 'self'".to_string())];
        assert!(assess("https://ok.example/", &r, &h).is_empty());
    }

    #[test]
    fn password_over_http() {
        let out = assess("http://forum.example/login", &json!({"pwHttp": true}), &[]);
        assert_eq!(out[0].level, 3);
        let out = assess("http://mafreebox.freebox.fr/login", &json!({"pwHttp": false}), &[]);
        assert!(out.is_empty());
    }

    #[test]
    fn bootstrap_branches() {
        let mut o = Vec::new();
        check_lib("bootstrap", "3.3.7", &mut o);
        assert!(o[0].detail.contains("3.4.1"));
        let mut o = Vec::new();
        check_lib("bootstrap", "4.6.2", &mut o);
        assert!(o.is_empty());
    }
}

#[cfg(test)]
mod real_tests {
    use super::*;
    use serde_json::json;

    /// Cas réel relevé sur un site de streaming (jQuery 2.2.4 + jQuery UI 1.9.2) : alerte « moyenne », pas de bandeau.
    #[test]
    fn streaming_site() {
        let r = json!({"libs":[{"name":"jquery","version":"2.2.4"},{"name":"jquery-ui","version":"1.9.2"}],"cookies":["_ym_uid"]});
        let out = assess("https://streaming.example/serie.html", &r, &[]);
        assert_eq!(out.iter().map(|f| f.level).max(), Some(2));
        assert!(out.iter().any(|f| f.title.contains("jQuery 2.2.4 : 3 faille(s)")), "{out:?}");
    }
}
