//! Pont JNI : l'appli Android (Kotlin) appelle ici le même cœur que RustNgo pour Windows
//! (moteur de blocage adblock-rust, scripts anti-pop-up, analyse de sécurité passive).

use adblock::Engine;
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use rustngo::filters::{self, Decision};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, RwLock};

struct Core {
    engine: Arc<Engine>,
    popups: Arc<HashSet<String>>,
}

static CORE: RwLock<Option<Core>> = RwLock::new(None);

fn engine() -> Option<(Arc<Engine>, Arc<HashSet<String>>)> {
    CORE.read().ok()?.as_ref().map(|c| (c.engine.clone(), c.popups.clone()))
}

fn set_core(engine: Engine, popups: HashSet<String>) {
    if let Ok(mut w) = CORE.write() {
        *w = Some(Core { engine: Arc::new(engine), popups: Arc::new(popups) });
    }
}

fn get(env: &mut JNIEnv, s: &JString) -> String {
    if s.is_null() {
        return String::new();
    }
    env.get_string(s).map(|v| v.into()).unwrap_or_default()
}

fn out(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s).map(|j| j.into_raw()).unwrap_or(std::ptr::null_mut())
}

fn out_opt(env: &mut JNIEnv, s: Option<String>) -> jstring {
    match s {
        Some(v) => out(env, &v),
        None => std::ptr::null_mut(),
    }
}

// ------------------------------------------------------------------ logique (testable sans JNI)

/// Charge le moteur en cache (sinon les règles intégrées). Renvoie un petit compte rendu.
pub fn init(dir: &str, cookies: bool, user_rules: &str) -> String {
    let dir = Path::new(dir);
    let popups = filters::load_popups(dir);
    if !user_rules.trim().is_empty() {
        let r = filters::update_with(dir, None, cookies, user_rules);
        if let Some(e) = r.engine {
            set_core(e, filters::load_popups(dir));
            return "listes locales + règles personnelles".into();
        }
    }
    match filters::load_cached(dir, cookies) {
        Some(e) => {
            set_core(e, popups);
            "listes en cache".into()
        }
        None => {
            set_core(filters::builtin_engine(), popups);
            "règles intégrées (listes pas encore téléchargées)".into()
        }
    }
}

/// Listes à télécharger : JSON [[nom, url], …] (vide si le cache est récent).
pub fn lists_to_fetch(dir: &str, cookies: bool, force: bool) -> String {
    if !force && !filters::lists_need_update(Path::new(dir), cookies) {
        return "[]".into();
    }
    let v: Vec<[&str; 2]> = filters::LISTS.iter().filter(|(_, _, c)| cookies || !*c).map(|(n, u, _)| [*n, *u]).collect();
    serde_json::to_string(&v).unwrap_or_else(|_| "[]".into())
}

/// Reconstruit le moteur à partir des fichiers « nom.part » téléchargés par l'appli.
pub fn rebuild(dir: &str, cookies: bool, user_rules: &str) -> String {
    let d = Path::new(dir);
    let fetched = |_url: &str, tmp: &Path| tmp.exists();
    let r = filters::update_with(d, Some(&fetched), cookies, user_rules);
    let n = r.lists_ok;
    match r.engine {
        Some(e) => {
            set_core(e, filters::load_popups(d));
            format!("{n} liste(s) mise(s) à jour, {} Ko de règles", r.rules_bytes / 1024)
        }
        None => "aucune liste disponible".into(),
    }
}

/// Décision pour une requête : None = laisser passer, Some("") = bloquer, Some("data:…") = remplacer.
pub fn check(url: &str, source: &str, rtype: &str) -> Option<String> {
    let (e, _) = engine()?;
    match filters::decide(&e, url, source, rtype) {
        Decision::Allow => None,
        Decision::Block => Some(String::new()),
        Decision::Redirect(data) => Some(data),
    }
}

/// Fenêtre surgissante publicitaire ?
pub fn is_ad_popup(url: &str, opener: &str) -> bool {
    let host = rustngo::util::host_of(url);
    if host.is_empty() {
        return false;
    }
    if filters::looks_like_ad_link(url) && rustngo::util::host_of(opener) != host {
        return true;
    }
    match engine() {
        Some((e, popups)) => filters::is_popup_domain(&popups, &host) || filters::should_block(&e, url, opener, "subdocument"),
        None => false,
    }
}

pub fn assess(url: &str, report: &str) -> String {
    let mut v: serde_json::Value = serde_json::from_str(report).unwrap_or(serde_json::Value::Null);
    // evaluateJavascript renvoie la chaîne JSON… encodée en JSON
    if let serde_json::Value::String(inner) = &v {
        v = serde_json::from_str(inner).unwrap_or(serde_json::Value::Null);
    }
    if v.is_null() {
        return "[]".into();
    }
    let findings = rustngo::security::assess(url, &v, &[]);
    let list: Vec<serde_json::Value> = findings
        .iter()
        .map(|f| serde_json::json!({"level": f.level, "name": rustngo::security::level_name(f.level), "title": f.title, "detail": f.detail}))
        .collect();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".into())
}

// ------------------------------------------------------------------ fonctions JNI

// Noms imposés par JNI : Java_<paquet>_<classe>_<méthode> (classe com.ardiiigamer.rustngo.Core)

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nInit<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, dir: JString<'l>, cookies: jboolean, rules: JString<'l>) -> jstring {
    let (d, r) = (get(&mut env, &dir), get(&mut env, &rules));
    let s = init(&d, cookies != 0, &r);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nListsToFetch<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, dir: JString<'l>, cookies: jboolean, force: jboolean) -> jstring {
    let d = get(&mut env, &dir);
    let s = lists_to_fetch(&d, cookies != 0, force != 0);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nRebuild<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, dir: JString<'l>, cookies: jboolean, rules: JString<'l>) -> jstring {
    let (d, r) = (get(&mut env, &dir), get(&mut env, &rules));
    let s = rebuild(&d, cookies != 0, &r);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nCheck<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, url: JString<'l>, source: JString<'l>, rtype: JString<'l>) -> jstring {
    let (u, s, t) = (get(&mut env, &url), get(&mut env, &source), get(&mut env, &rtype));
    let r = check(&u, &s, &t);
    out_opt(&mut env, r)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nIsAdPopup<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, url: JString<'l>, opener: JString<'l>) -> jboolean {
    let (u, o) = (get(&mut env, &url), get(&mut env, &opener));
    if is_ad_popup(&u, &o) { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nEarlyScript<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, on: jboolean, allow_json: JString<'l>) -> jstring {
    let a = get(&mut env, &allow_json);
    let allow: Vec<String> = serde_json::from_str(&a).unwrap_or_default();
    let s = filters::early_script(on != 0, &allow);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nScriptlets<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, url: JString<'l>) -> jstring {
    let u = get(&mut env, &url);
    let r = engine().and_then(|(e, _)| filters::scriptlets_for(&e, &u));
    out_opt(&mut env, r)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nCosmetic<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, url: JString<'l>) -> jstring {
    let u = get(&mut env, &url);
    let r = engine().and_then(|(e, _)| filters::cosmetic_script(&e, &u));
    out_opt(&mut env, r)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nYoutubeScript<'l>(mut env: JNIEnv<'l>, _: JClass<'l>) -> jstring {
    out(&mut env, filters::YOUTUBE_JS)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nSecurityScript<'l>(mut env: JNIEnv<'l>, _: JClass<'l>) -> jstring {
    out(&mut env, rustngo::security::SECURITY_JS)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nAssess<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, url: JString<'l>, report: JString<'l>) -> jstring {
    let (u, r) = (get(&mut env, &url), get(&mut env, &report));
    let s = assess(&u, &r);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nToUrl<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, input: JString<'l>, search: JString<'l>) -> jstring {
    let (i, e) = (get(&mut env, &input), get(&mut env, &search));
    let s = rustngo::util::to_url(&i, &e);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nHost<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, url: JString<'l>) -> jstring {
    let u = get(&mut env, &url);
    let s = rustngo::util::host_of(&u);
    out(&mut env, &s)
}

// ------------------------------------------------------------------ mises à jour de l'appli

/// Version plus récente que `current` publiée sur GitHub, avec son APK : {"version", "tag", "url",
/// "digest", "shaUrl"} ; chaîne vide s'il n'y a rien de plus récent.
fn update_info(json: &str, current: &str) -> String {
    let Some(rel) = rustngo::update::parse_release_for(json, "RustNgo-android.apk") else { return String::new() };
    let cur = rustngo::update::parse_version(current).unwrap_or((0, 0, 0));
    if rel.version <= cur {
        return String::new();
    }
    let (a, b, c) = rel.version;
    serde_json::json!({"version": format!("{a}.{b}.{c}"), "tag": rel.tag, "url": rel.exe_url, "digest": rel.digest, "shaUrl": rel.sha_url}).to_string()
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nUpdateInfo<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, json: JString<'l>, current: JString<'l>) -> jstring {
    let (j, c) = (get(&mut env, &json), get(&mut env, &current));
    let s = update_info(&j, &c);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nShaFromFile<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, text: JString<'l>) -> jstring {
    let t = get(&mut env, &text);
    let s = rustngo::update::sha_from_file(&t).unwrap_or_default();
    out(&mut env, &s)
}

// ------------------------------------------------------------------ vols (même règles que sous Windows)

/// Adresse de l'API Travelpayouts pour une recherche de la page Vols, ou « ERR:raison ».
fn vols_api_url(path: &str, params: &str) -> String {
    let p: serde_json::Value = serde_json::from_str(params).unwrap_or(serde_json::Value::Null);
    match rustngo::flights::api_url(path, &p) {
        Ok(u) => u,
        Err(e) => format!("ERR:{e}"),
    }
}

fn vols_requests(alerts: &str) -> String {
    let a = rustngo::flights::sanitize_alerts(&serde_json::from_str(alerts).unwrap_or(serde_json::Value::Null));
    serde_json::to_string(&rustngo::flights::alert_requests(&a)).unwrap_or_else(|_| "[]".into())
}

/// Applique les réponses des vérifications (« [[id, corps ou null], …] ») aux alertes.
fn vols_apply(alerts: &str, results: &str, now: u64) -> String {
    let mut a = rustngo::flights::sanitize_alerts(&serde_json::from_str(alerts).unwrap_or(serde_json::Value::Null));
    let res: Vec<(String, Option<String>)> = serde_json::from_str(results).unwrap_or_default();
    let msgs = rustngo::flights::apply_results(&mut a, &res, now);
    let notice = rustngo::flights::notice(&msgs);
    serde_json::json!({"alerts": a, "messages": msgs, "notice": notice}).to_string()
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nVolsApiUrl<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, path: JString<'l>, params: JString<'l>) -> jstring {
    let (a, b) = (get(&mut env, &path), get(&mut env, &params));
    let s = vols_api_url(&a, &b);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nVolsValidToken<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, t: JString<'l>) -> jboolean {
    let t = get(&mut env, &t);
    if rustngo::flights::valid_token(&t) { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nVolsValidMarker<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, m: JString<'l>) -> jboolean {
    let m = get(&mut env, &m);
    if rustngo::flights::valid_marker(&m) { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nVolsTokenCheckUrl<'l>(mut env: JNIEnv<'l>, _: JClass<'l>) -> jstring {
    out(&mut env, &rustngo::flights::token_check_url())
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nVolsSanitize<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, alerts: JString<'l>) -> jstring {
    let a = get(&mut env, &alerts);
    let v = rustngo::flights::sanitize_alerts(&serde_json::from_str(&a).unwrap_or(serde_json::Value::Null));
    let s = serde_json::to_string(&v).unwrap_or_else(|_| "[]".into());
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nVolsRequests<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, alerts: JString<'l>) -> jstring {
    let a = get(&mut env, &alerts);
    let s = vols_requests(&a);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nVolsApply<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, alerts: JString<'l>, results: JString<'l>, now: jni::sys::jlong) -> jstring {
    let (a, r) = (get(&mut env, &alerts), get(&mut env, &results));
    let s = vols_apply(&a, &r, now.max(0) as u64);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nVolsSafeOpen<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, url: JString<'l>) -> jboolean {
    let u = get(&mut env, &url);
    if rustngo::flights::safe_open_url(&u) { JNI_TRUE } else { JNI_FALSE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_logic() {
        let dir = std::env::temp_dir().join("rustngo-android-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let d = dir.to_string_lossy().to_string();
        assert!(init(&d, false, "").contains("intégrées"));
        assert_eq!(check("https://securepubads.g.doubleclick.net/tag/js/gpt.js", "https://www.lemonde.fr/", "script").as_deref().map(|s| !s.starts_with("data:") || s.len() > 5), Some(true));
        assert!(check("https://www.lemonde.fr/article.html", "https://www.lemonde.fr/", "document").is_none());
        assert!(is_ad_popup("https://untied.example/4/7f5f353efe7a67cced3b879729387124?psid=1", "https://lecteur.example/e/x"));
        assert!(!is_ad_popup("https://accounts.google.com/o/oauth2/auth", "https://site.fr/"));
        let lists: Vec<[String; 2]> = serde_json::from_str(&lists_to_fetch(&d, false, false)).unwrap();
        assert!(lists.len() >= 6);
        let a = assess("http://forum.example/login", r#"{"pwHttp":true}"#);
        assert!(a.contains("Mot de passe"));
        // rapport encodé deux fois (tel que renvoyé par evaluateJavascript)
        let twice = serde_json::to_string(&r#"{"pwHttp":true}"#).unwrap();
        assert!(assess("http://forum.example/login", &twice).contains("Mot de passe"));
    }

    #[test]
    fn mises_a_jour_et_vols() {
        let rel = r#"{"tag_name":"v0.4.0","draft":false,"prerelease":false,"assets":[
            {"name":"RustNgo-android.apk","digest":"sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","browser_download_url":"https://github.com/A/R/releases/download/v0.4.0/RustNgo-android.apk"}]}"#;
        let i: serde_json::Value = serde_json::from_str(&update_info(rel, "0.3.9")).unwrap();
        assert_eq!(i["version"], "0.4.0");
        assert!(i["url"].as_str().unwrap().ends_with(".apk"));
        assert_eq!(update_info(rel, "0.4.0"), "");
        assert_eq!(update_info(&rel.replace("RustNgo-android.apk\"", "autre.apk\""), "0.1.0"), "");
        assert!(vols_api_url("prices_for_dates", r#"{"origin":"PAR","destination":"BCN","currency":"eur"}"#).starts_with("https://api.travelpayouts.com/"));
        assert!(vols_api_url("../secret", "{}").starts_with("ERR:"));
        assert_eq!(vols_requests("[]"), "[]");
        let r: serde_json::Value = serde_json::from_str(&vols_apply("[]", "[]", 1)).unwrap();
        assert!(r["alerts"].as_array().unwrap().is_empty() && r["notice"].is_null());
    }
}
