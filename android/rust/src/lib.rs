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

// ------------------------------------------------------------------ traduction (pages et sous-titres)

/// Lots de textes à envoyer à Google : les adresses à appeler, dans l'ordre.
fn tr_groups(texts: &[String]) -> (Vec<usize>, Vec<Vec<usize>>) {
    let todo: Vec<usize> = (0..texts.len()).filter(|i| !rustngo::translate::skip(&texts[*i])).collect();
    let parts: Vec<&str> = todo.iter().map(|i| texts[*i].trim()).collect();
    (todo, rustngo::translate::batches(&parts, 4500))
}

fn tr_prepare(texts_json: &str) -> String {
    let texts: Vec<String> = serde_json::from_str(texts_json).unwrap_or_default();
    let (todo, groups) = tr_groups(&texts);
    let urls: Vec<String> = groups
        .iter()
        .map(|g| {
            let flat: Vec<String> = g.iter().map(|k| texts[todo[*k]].trim().replace('\n', " ")).collect();
            let refs: Vec<&str> = flat.iter().map(|x| x.as_str()).collect();
            rustngo::translate::url_auto_multi(&refs)
        })
        .collect();
    serde_json::to_string(&urls).unwrap_or_else(|_| "[]".into())
}

/// Réponses de Google (une par adresse, null si échec) → traductions (null : garder l'original) et langue principale.
fn tr_finish(texts_json: &str, bodies_json: &str, spoken: bool) -> String {
    let texts: Vec<String> = serde_json::from_str(texts_json).unwrap_or_default();
    let bodies: Vec<Option<String>> = serde_json::from_str(bodies_json).unwrap_or_default();
    let (todo, groups) = tr_groups(&texts);
    let mut out: Vec<Option<String>> = vec![None; texts.len()];
    let mut langs: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (g, body) in groups.iter().zip(bodies.iter()) {
        let Some(body) = body else { continue };
        let Some(res) = rustngo::translate::parse_auto_multi(body, g.len()) else { continue };
        for (k, (fr, lang)) in g.iter().zip(res) {
            let i = todo[*k];
            *langs.entry(lang.clone()).or_default() += 1;
            if !rustngo::translate::is_target(&lang) && !fr.trim().is_empty() {
                out[i] = Some(rustngo::translate::finish(&lang, texts[i].trim(), &fr, spoken));
            }
        }
    }
    let lang = langs.into_iter().max_by_key(|(_, n)| *n).map(|(l, _)| l).unwrap_or_default();
    serde_json::json!({"out": out, "lang": lang}).to_string()
}

fn sub_texts(file: &str) -> String {
    match rustngo::translate::SubFile::parse(file) {
        Some(f) => serde_json::to_string(&f.texts()).unwrap_or_default(),
        None => String::new(),
    }
}

fn sub_rebuild(file: &str, out_json: &str) -> String {
    let out: Vec<Option<String>> = serde_json::from_str(out_json).unwrap_or_default();
    rustngo::translate::SubFile::parse(file).map(|f| f.rebuild(&out)).unwrap_or_default()
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nTrPrepare<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, texts: JString<'l>) -> jstring {
    let t = get(&mut env, &texts);
    let s = tr_prepare(&t);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nTrFinish<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, texts: JString<'l>, bodies: JString<'l>, spoken: jboolean) -> jstring {
    let (t, b) = (get(&mut env, &texts), get(&mut env, &bodies));
    let s = tr_finish(&t, &b, spoken == JNI_TRUE);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nSubTexts<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, file: JString<'l>) -> jstring {
    let f = get(&mut env, &file);
    let s = sub_texts(&f);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nSubRebuild<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, file: JString<'l>, outs: JString<'l>) -> jstring {
    let (f, o) = (get(&mut env, &file), get(&mut env, &outs));
    let s = sub_rebuild(&f, &o);
    out(&mut env, &s)
}

// ------------------------------------------------------------------ scripts des pages (mêmes que sous Windows)

const PAGE_JS: &str = include_str!("../../../assets/page.js");
const TR_JS: &str = include_str!("../../../assets/translate.js");
const PAGE_TR_JS: &str = include_str!("pagetr.js");
const ARTICLE_JS: &str = include_str!("../../../assets/article.js");
const READABILITY_JS: &str = include_str!("../../../assets/readability.js");

/// Mode lecture des articles (Readability) avec lecture à voix haute par la synthèse d'Android,
/// relié à l'appli par l'objet `RustNgoPage` (même jeton que les aides de la page).
fn article_script(nonce: &str, mode: &str, prefs: &str) -> String {
    let prefs: serde_json::Value = serde_json::from_str(prefs).unwrap_or(serde_json::Value::Null);
    let mode = if mode == "speak" { "speak" } else { "read" };
    let cfg = serde_json::json!({"n": nonce, "prefs": prefs, "mode": mode, "native": "always"});
    let js = ARTICLE_JS
        .replace("window.chrome && window.chrome.webview", "window.RustNgoPage")
        .replace("// __READABILITY__", READABILITY_JS)
        .replace("__ARTCFG__", &cfg.to_string());
    rustngo::i18n::localize_script(&js)
}

/// « Lire plus tard » : article envoyé par la page, vérifié (JSON vide s'il est refusé).
fn later_clean(json: &str, now: i64) -> String {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    rustngo::later::from_page(&v, now.max(0) as u64).and_then(|a| serde_json::to_string(&a).ok()).unwrap_or_default()
}

/// Page de lecture hors ligne (sans script) d'un article gardé.
fn later_html(json: &str, saved_on: &str) -> String {
    serde_json::from_str::<rustngo::later::Article>(json).map(|a| rustngo::later::render_html(&a, saved_on)).unwrap_or_default()
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nLaterClean<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, json: JString<'l>, now: jni::sys::jlong) -> jstring {
    let j = get(&mut env, &json);
    let s = later_clean(&j, now);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nLaterHtml<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, json: JString<'l>, saved_on: JString<'l>) -> jstring {
    let (j, d) = (get(&mut env, &json), get(&mut env, &saved_on));
    let s = later_html(&j, &d);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nArticleScript<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, nonce: JString<'l>, mode: JString<'l>, prefs: JString<'l>) -> jstring {
    let (n, m, p) = (get(&mut env, &nonce), get(&mut env, &mode), get(&mut env, &prefs));
    let s = article_script(&n, &m, &p);
    out(&mut env, &s)
}

/// Aides de la page (mode sombre des sites, chapitres de scans, position de lecture), reliées à
/// l'appli par l'objet `RustNgoPage`.
fn page_script(nonce: &str, cfg: &str) -> String {
    let js = PAGE_JS.replace("window.chrome && window.chrome.webview", "window.RustNgoPage").replace("__PAGENONCE__", nonce).replace("__PAGECFG__", cfg);
    rustngo::i18n::localize_script(&js)
}

/// Sous-titres des vidéos traduits, reliés à l'appli par l'objet `RustNgoTr`.
fn subs_script(nonce: &str) -> String {
    let cfg = serde_json::json!({"subs": true, "tl": rustngo::i18n::current().google()});
    let js = TR_JS.replace("window.chrome && window.chrome.webview", "window.RustNgoTr").replace("__TRNONCE__", nonce).replace("__TRCFG__", &cfg.to_string());
    rustngo::i18n::localize_script(&js)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nPageScript<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, nonce: JString<'l>, cfg: JString<'l>) -> jstring {
    let (n, c) = (get(&mut env, &nonce), get(&mut env, &cfg));
    let s = page_script(&n, &c);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nSubsScript<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, nonce: JString<'l>) -> jstring {
    let n = get(&mut env, &nonce);
    let s = subs_script(&n);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nPageTrScript<'l>(mut env: JNIEnv<'l>, _: JClass<'l>) -> jstring {
    out(&mut env, PAGE_TR_JS)
}

// ------------------------------------------------------------------ langue de l'interface

/// Choisit la langue (réglage « auto », « fr », « en » ou « zh » ; langue du téléphone) et renvoie son code.
fn set_lang(setting: &str, system: &str) -> String {
    let l = rustngo::i18n::resolve(setting, system);
    rustngo::i18n::set(l);
    l.code().to_string()
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nSetLang<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, setting: JString<'l>, system: JString<'l>) -> jstring {
    let (a, b) = (get(&mut env, &setting), get(&mut env, &system));
    let s = set_lang(&a, &b);
    out(&mut env, &s)
}

/// Dictionnaire de la langue choisie (texte français → traduction), « {} » vide en français.
#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nI18nDict<'l>(mut env: JNIEnv<'l>, _: JClass<'l>) -> jstring {
    let l = rustngo::i18n::current();
    let s = if l == rustngo::i18n::Lang::Fr { "{}" } else { rustngo::i18n::dict_json(l) };
    out(&mut env, s)
}

/// Page de l'interface (Nouvel onglet, Vols) avec le moteur de traduction.
#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nI18nPage<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, html: JString<'l>) -> jstring {
    let h = get(&mut env, &html);
    let s = rustngo::i18n::page(&h);
    out(&mut env, &s)
}

// ------------------------------------------------------------------ synchronisation avec le PC (réseau local)

/// Associations en cours (le temps que l'utilisateur compare les codes).
static PAIRS: std::sync::Mutex<Vec<(i64, rustngo::sync::PairPending)>> = std::sync::Mutex::new(Vec::new());

fn sync_discover() -> String {
    serde_json::Value::from(rustngo::sync::discover(std::time::Duration::from_millis(1500))).to_string()
}

fn sync_pair_start(addr: &str, my_id: &str, my_name: &str) -> String {
    match rustngo::sync::pair_start(addr.trim(), my_id, my_name) {
        Ok(p) => {
            let h = (u64::from_le_bytes(rustngo::sync::random_bytes::<8>()) >> 2) as i64;
            let v = serde_json::json!({"ok": true, "h": h, "code": p.code, "pcId": p.pc_id, "pcName": p.pc_name});
            let mut l = PAIRS.lock().unwrap();
            l.push((h, p));
            while l.len() > 3 {
                l.remove(0);
            }
            v.to_string()
        }
        Err(e) => serde_json::json!({"ok": false, "error": e}).to_string(),
    }
}

fn sync_pair_finish(h: i64, accept: bool) -> String {
    let p = {
        let mut l = PAIRS.lock().unwrap();
        l.iter().position(|(x, _)| *x == h).map(|i| l.remove(i).1)
    };
    let Some(p) = p else { return serde_json::json!({"ok": false, "error": "Association expirée : recommence."}).to_string() };
    match p.finish(accept) {
        Ok(k) => serde_json::json!({"ok": true, "key": rustngo::sync::hex(&k)}).to_string(),
        Err(e) => serde_json::json!({"ok": false, "error": e}).to_string(),
    }
}

fn sync_run(addr: &str, my_id: &str, key_hex: &str, payload: &str) -> String {
    let err = |e: &str| serde_json::json!({"op": "error", "error": e}).to_string();
    let Some(key) = rustngo::sync::unhex(key_hex).and_then(|b| <[u8; 32]>::try_from(b).ok()) else { return err("Clé d'association illisible : associe à nouveau le téléphone.") };
    let Ok(payload) = serde_json::from_str::<serde_json::Value>(payload) else { return err("données illisibles") };
    match rustngo::sync::exchange(addr.trim(), my_id, &key, &payload) {
        Ok(v) => v.to_string(),
        Err(e) => err(&e),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nSyncNewId<'l>(mut env: JNIEnv<'l>, _: JClass<'l>) -> jstring {
    out(&mut env, &rustngo::sync::new_device_id())
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nSyncDiscover<'l>(mut env: JNIEnv<'l>, _: JClass<'l>) -> jstring {
    let s = sync_discover();
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nSyncPairStart<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, addr: JString<'l>, id: JString<'l>, name: JString<'l>) -> jstring {
    let (a, i, n) = (get(&mut env, &addr), get(&mut env, &id), get(&mut env, &name));
    let s = sync_pair_start(&a, &i, &n);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nSyncPairFinish<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, h: jni::sys::jlong, accept: jboolean) -> jstring {
    let s = sync_pair_finish(h, accept == JNI_TRUE);
    out(&mut env, &s)
}

#[no_mangle]
pub extern "system" fn Java_com_ardiiigamer_rustngo_Core_nSyncRun<'l>(mut env: JNIEnv<'l>, _: JClass<'l>, addr: JString<'l>, id: JString<'l>, key: JString<'l>, payload: JString<'l>) -> jstring {
    let (a, i, k, p) = (get(&mut env, &addr), get(&mut env, &id), get(&mut env, &key), get(&mut env, &payload));
    let s = sync_run(&a, &i, &k, &p);
    out(&mut env, &s)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Pc(std::sync::Mutex<Option<[u8; 32]>>);

    impl rustngo::sync::Host for Pc {
        fn me(&self) -> (String, String) {
            ("00112233445566778899aabbccddeeff".into(), "Bureau".into())
        }
        fn pairing_open(&self) -> bool {
            true
        }
        fn ask_pair(&self, _: u64, _: &str, _: &str, _: &str, answer: std::sync::mpsc::Sender<bool>) {
            let _ = answer.send(true);
        }
        fn pair_cancelled(&self, _: u64, _: &str) {}
        fn paired(&self, _: u64, _: &str, _: &str, key: [u8; 32]) {
            *self.0.lock().unwrap() = Some(key);
        }
        fn key_for(&self, _: &str) -> Option<[u8; 32]> {
            *self.0.lock().unwrap()
        }
        fn exchange(&self, _: &str, req: serde_json::Value) -> Option<serde_json::Value> {
            Some(serde_json::json!({"op": "done", "n": req["bookmarks"].as_array().map(|a| a.len())}))
        }
    }

    #[test]
    fn mode_lecture() {
        let s = article_script("abc", "speak", r#"{"size":22}"#);
        assert!(s.contains("window.RustNgoPage") && !s.contains("window.chrome"));
        assert!(s.contains(r#""native":"always""#) && s.contains(r#""mode":"speak""#) && s.contains(r#""size":22"#));
        assert!(s.contains("function Readability") && !s.contains("__ARTCFG__"));
        assert!(article_script("x", "autre", "pas du json").contains(r#""mode":"read""#));
        assert!(article_script("x", "keep", "{}").contains(r#""mode":"read""#), "le mode « garder » passe par le bouton du mode lecture");
        let long = "Un texte assez long pour être un vrai article, avec plusieurs mots et des phrases. ".repeat(8);
        let a = later_clean(&serde_json::json!({"url": "https://site.example/a", "title": "Titre", "blocks": [{"k": "p", "t": long}]}).to_string(), 7);
        assert!(a.contains(r#""id":""#));
        assert!(later_html(&a, "10/12/2026").contains("<h1>Titre</h1>"));
        assert_eq!(later_clean("{}", 7), "");
    }

    #[test]
    fn langue_de_l_interface() {
        assert_eq!(set_lang("auto", "zh-Hans-CN"), "zh");
        let sub = subs_script("n");
        assert!(sub.contains(r#""tl":"zh-CN""#) && !sub.contains("__I18N__"));
        assert_eq!(set_lang("en", "fr-FR"), "en");
        assert!(article_script("x", "read", "{}").contains("Read later"));
        assert_eq!(set_lang("auto", "fr-FR"), "fr");
        assert!(page_script("x", "{}").contains("__LANG__") == false);
    }

    #[test]
    fn synchro_avec_le_pc() {
        let pc = std::sync::Arc::new(Pc(std::sync::Mutex::new(None)));
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        {
            let pc = pc.clone();
            std::thread::spawn(move || {
                for s in l.incoming().take(2) {
                    let pc = pc.clone();
                    std::thread::spawn(move || {
                        let _ = rustngo::sync::serve(s.unwrap(), &*pc);
                    });
                }
            });
        }
        let id = rustngo::sync::new_device_id();
        let v: serde_json::Value = serde_json::from_str(&sync_pair_start(&addr, &id, "Pixel")).unwrap();
        assert_eq!(v["ok"], true, "{v}");
        assert_eq!(v["pcName"], "Bureau");
        let f: serde_json::Value = serde_json::from_str(&sync_pair_finish(v["h"].as_i64().unwrap(), true)).unwrap();
        let key = f["key"].as_str().unwrap().to_string();
        let r: serde_json::Value = serde_json::from_str(&sync_run(&addr, &id, &key, r#"{"op":"sync","bookmarks":[{"url":"https://a/"}]}"#)).unwrap();
        assert_eq!(r["n"], 1, "{r}");
        // association inconnue, clé illisible, PC injoignable
        assert_eq!(serde_json::from_str::<serde_json::Value>(&sync_pair_finish(42, true)).unwrap()["ok"], false);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&sync_run(&addr, &id, "zz", "{}")).unwrap()["op"], "error");
        let bad: serde_json::Value = serde_json::from_str(&sync_pair_start("127.0.0.1:1", &id, "x")).unwrap();
        assert!(bad["error"].as_str().unwrap().contains("Impossible de joindre"));
    }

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

    #[test]
    fn traduction_et_scripts() {
        let texts = r#"["Hello world", "42", "https://example.com", "Good morning"]"#;
        let urls: Vec<String> = serde_json::from_str(&tr_prepare(texts)).unwrap();
        assert_eq!(urls.len(), 1);
        assert!(urls[0].contains("q=Hello%20world") && urls[0].contains("q=Good%20morning") && !urls[0].contains("q=42"));
        let body = r#"[["Bonjour le monde","en"],["Bonjour","en"]]"#;
        let r: serde_json::Value = serde_json::from_str(&tr_finish(texts, &serde_json::to_string(&vec![Some(body)]).unwrap(), false)).unwrap();
        assert_eq!(r["out"][0], "Bonjour le monde");
        assert!(r["out"][1].is_null() && r["out"][2].is_null());
        assert_eq!(r["lang"], "en");
        let vtt = "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHello\n";
        let t: Vec<String> = serde_json::from_str(&sub_texts(vtt)).unwrap();
        assert_eq!(t, vec!["Hello"]);
        assert!(sub_rebuild(vtt, r#"["Bonjour"]"#).contains("Bonjour"));
        assert_eq!(sub_texts("pas des sous-titres"), "");
        let p = page_script("abc", "{}");
        assert!(p.contains("window.RustNgoPage") && !p.contains("chrome.webview") && p.contains("'abc'"));
        assert!(subs_script("xyz").contains("window.RustNgoTr"));
    }
}
