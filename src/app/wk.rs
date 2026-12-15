//! Linux : mêmes fonctions que `wv2.rs` (WebView2 sous Windows), avec WebKitGTK.
//! Ce que WebKitGTK ne propose pas (interception de chaque requête, protocole DevTools, pause d'un
//! téléchargement, numéro de processus…) est sans effet ; le reste de RustNgo s'en accommode.

#![allow(dead_code)]

use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use webkit2gtk::{
    DownloadExt, FindControllerExt, NetworkProxyMode, NetworkProxySettings, PolicyDecisionExt, PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt, FindOptions, LoadEvent, URIRequestExt, URIResponseExt, UserContentInjectedFrames, UserContentManagerExt, UserScript, UserScriptInjectionTime,
    WebContextExt, WebResourceExt, WebViewExt, WebsiteDataManagerExt, WebsiteDataTypes,
};

pub type Wv = webkit2gtk::WebView;
pub type Ctl = webkit2gtk::WebView;

/// Pas d'« environnement » partagé à transmettre sous Linux : le contexte web commun suffit.
#[derive(Clone, Default, Debug)]
pub struct Env;

/// Les pages de RustNgo (Vols, traduction, lecture…) parlent au navigateur par `window.__rngwv`
/// sous Linux (équivalent de `window.chrome.webview` de WebView2, sans créer d'objet « chrome »
/// que certains sites prendraient pour Chrome).
pub fn bridge(js: &str) -> String {
    // le pont est posé en tête : les scripts donnés à la création de la vue passent avant BRIDGE_JS
    // (ajouté ensuite), et sans lui ils s'arrêtaient tout de suite (mode sombre, gestes…)
    format!("{BRIDGE_JS}\n{}", js.replace("window.chrome && window.chrome.webview", "window.__rngwv"))
}

/// Page HTML de RustNgo (Vols) : le pont doit être dans un élément <script> (du texte avant <!doctype>
/// s'afficherait en haut de la page).
pub fn bridge_html(html: &str) -> String {
    let html = html.replace("window.chrome && window.chrome.webview", "window.__rngwv");
    // page chargée depuis la mémoire (adresse about:blank) : WebKit n'y pose pas les scripts de début de
    // document, le pont est donc écrit dans la page elle-même, en tête
    match html.find("<head>") {
        Some(i) => format!("{}<script>{BRIDGE_JS}</script>{}", &html[..i + 6], &html[i + 6..]),
        None => format!("<script>{BRIDGE_JS}</script>{html}"),
    }
}

/// Script posé dans chaque cadre : messagerie entre la page et RustNgo.
const BRIDGE_JS: &str = r#"(() => {
  const mh = window.webkit && window.webkit.messageHandlers;
  if (!mh || !mh.rngmsg || window.__rngwv) return;
  const L = [];
  const o = Object.freeze({
    postMessage(m) { mh.rngmsg.postMessage([String(location.href), typeof m === 'string' ? m : JSON.stringify(m)]); },
    addEventListener(t, f) { if (t === 'message' && typeof f === 'function') L.push(f); },
    removeEventListener(t, f) { const i = L.indexOf(f); if (i >= 0) L.splice(i, 1); },
  });
  Object.defineProperty(window, '__rngwv', { value: o });
  Object.defineProperty(window, '__rngdeliver', { value: (d) => { for (const f of L.slice()) { try { f({ data: d }); } catch (e) {} } } });
})();"#;

/// Page construite (équivalent de DOMContentLoaded côté WebView2).
const DOM_JS: &str = r#"(() => { try { window.webkit.messageHandlers.rngdom.postMessage(1); } catch (e) {} })();"#;
/// Éléments qui n'ont pas pu se charger (les règles de blocage WebKit ne préviennent pas) : 300 par page au plus.
const BLK_JS: &str = r#"(() => { let n = 0; addEventListener('error', (e) => { const t = e.target; if (!t || t === window || n >= 300) return; const u = String(t.currentSrc || t.src || t.href || ''); if (!/^https?:/.test(u)) return; n++; try { window.webkit.messageHandlers.rngblk.postMessage(u); } catch (x) {} }, true); })();"#;

type MsgFn = Rc<dyn Fn(String, String)>;
type DomFn = Rc<RefCell<dyn FnMut(&Wv)>>;
type FindFn = Rc<dyn Fn(i32, i32)>;

/// État propre à chaque vue : gestionnaires de messages, scripts posés, recherche dans la page.
#[derive(Default)]
struct St {
    /// la vue elle-même (pour lui poser les règles de blocage une fois compilées)
    view: RefCell<Option<glib::WeakRef<Wv>>>,
    /// règles de blocage WebKit actives sur cette vue (le site peut en être exclu)
    blocking: Cell<bool>,
    /// le site affiché est exclu du blocage
    excluded: Cell<bool>,
    msg: RefCell<Vec<MsgFn>>,
    dom: RefCell<Vec<DomFn>>,
    scripts: RefCell<HashMap<String, UserScript>>,
    next: Cell<u64>,
    find: RefCell<Option<FindFn>>,
    find_idx: Cell<i32>,
    find_n: Cell<i32>,
    /// élément de la page qui n'a pas pu se charger (peut-être bloqué) : compté par le bloqueur
    blk: RefCell<Option<Rc<dyn Fn(&str)>>>,
}

thread_local! {
    static PROXY_PORT: Cell<u16> = const { Cell::new(0) };
    /// règles de blocage WebKit compilées (une seule liste pour toutes les vues)
    static RULES: Cell<*mut webkit2gtk::ffi::WebKitUserContentFilter> = const { Cell::new(std::ptr::null_mut()) };
    static RULES_ID: RefCell<String> = const { RefCell::new(String::new()) };
    static RULES_ON: Cell<bool> = const { Cell::new(true) };
    static PROXIED: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
    static STATES: RefCell<HashMap<usize, Rc<St>>> = RefCell::new(HashMap::new());
    static DL_ROUTES: RefCell<HashMap<usize, Rc<DlRoute>>> = RefCell::new(HashMap::new());
    static DL_CONTEXTS: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
}

fn key(wv: &Wv) -> usize {
    use glib::translate::ToGlibPtr;
    let p: *mut webkit2gtk::ffi::WebKitWebView = wv.to_glib_none().0;
    p as usize
}

fn state(wv: &Wv) -> Rc<St> {
    let k = key(wv);
    if let Some(s) = STATES.with(|m| m.borrow().get(&k).cloned()) {
        return s;
    }
    let st = Rc::new(St::default());
    *st.view.borrow_mut() = Some(wv.downgrade());
    STATES.with(|m| m.borrow_mut().insert(k, st.clone()));
    wv.connect_destroy(move |_| {
        STATES.with(|m| m.borrow_mut().remove(&k));
        DL_ROUTES.with(|m| m.borrow_mut().remove(&k));
    });
    // mise au point : messages de la console des pages écrits sur la sortie standard
    if std::env::var("RUSTNGO_JS_CONSOLE").is_ok() {
        if let Some(s) = webkit2gtk::WebViewExt::settings(wv) {
            webkit2gtk::SettingsExt::set_enable_write_console_messages_to_stdout(&s, true);
        }
    }
    if let Some(ucm) = wv.user_content_manager() {
        ucm.register_script_message_handler("rngmsg");
        ucm.register_script_message_handler("rngdom");
        ucm.register_script_message_handler("rngblk");
        let weak = Rc::downgrade(&st);
        ucm.connect_script_message_received(Some("rngblk"), move |_, res| {
            let Some(st) = weak.upgrade() else { return };
            let Some(v) = res.js_value() else { return };
            let Some(json) = javascriptcore::ValueExt::to_json(&v, 0) else { return };
            let Ok(u) = serde_json::from_str::<String>(&json) else { return };
            if u.len() > 4000 || !u.starts_with("http") {
                return;
            }
            let cb = st.blk.borrow().clone();
            if let Some(cb) = cb {
                cb(&u);
            }
        });
        let weak = Rc::downgrade(&st);
        ucm.connect_script_message_received(Some("rngmsg"), move |_, res| {
            let Some(st) = weak.upgrade() else { return };
            let Some(v) = res.js_value() else { return };
            let Some(json) = javascriptcore::ValueExt::to_json(&v, 0) else { return };
            let Ok(serde_json::Value::Array(a)) = serde_json::from_str::<serde_json::Value>(&json) else { return };
            let src = a.first().and_then(|x| x.as_str()).unwrap_or("").to_string();
            let msg = a.get(1).and_then(|x| x.as_str()).unwrap_or("").to_string();
            let handlers: Vec<MsgFn> = st.msg.borrow().clone();
            for h in handlers {
                h(src.clone(), msg.clone());
            }
        });
        let weak = Rc::downgrade(&st);
        let wv2 = wv.downgrade();
        ucm.connect_script_message_received(Some("rngdom"), move |_, _| {
            let (Some(st), Some(wv)) = (weak.upgrade(), wv2.upgrade()) else { return };
            let handlers: Vec<DomFn> = st.dom.borrow().clone();
            for h in handlers {
                (h.borrow_mut())(&wv);
            }
        });
        ucm.add_script(&UserScript::new(BRIDGE_JS, UserContentInjectedFrames::AllFrames, UserScriptInjectionTime::Start, &[], &[]));
        ucm.add_script(&UserScript::new(DOM_JS, UserContentInjectedFrames::TopFrame, UserScriptInjectionTime::End, &[], &[]));
        ucm.add_script(&UserScript::new(BLK_JS, UserContentInjectedFrames::AllFrames, UserScriptInjectionTime::Start, &[], &[]));
    }
    st
}

/// Filtre réseau local de RustNgo : toutes les connexions des pages y passent (sauf le PC lui-même).
pub fn set_proxy_port(port: u16) {
    PROXY_PORT.with(|p| p.set(port));
}

// ------------------------------------------------------------------ règles de blocage WebKit

/// Pose ou retire les règles sur une vue selon l'état voulu (bloqueur actif, site non exclu).
fn apply_rules(wv: &Wv, st: &St) {
    use glib::translate::ToGlibPtr;
    let f = RULES.with(|r| r.get());
    let want = !f.is_null() && RULES_ON.with(|o| o.get()) && !st.excluded.get();
    if want == st.blocking.get() {
        return;
    }
    let Some(ucm) = wv.user_content_manager() else { return };
    let m: *mut webkit2gtk::ffi::WebKitUserContentManager = ucm.to_glib_none().0;
    unsafe {
        if want {
            webkit2gtk::ffi::webkit_user_content_manager_add_filter(m, f);
        } else {
            webkit2gtk::ffi::webkit_user_content_manager_remove_all_filters(m);
        }
    }
    st.blocking.set(want);
}

fn apply_rules_all() {
    let all: Vec<Rc<St>> = STATES.with(|m| m.borrow().values().cloned().collect());
    for st in all {
        let wv = st.view.borrow().as_ref().and_then(|w| w.upgrade());
        if let Some(wv) = wv {
            // nouvelle liste : on retire l'ancienne avant de poser celle-ci
            if st.blocking.get() {
                st.blocking.set(false);
                if let Some(ucm) = wv.user_content_manager() {
                    use glib::translate::ToGlibPtr;
                    let m: *mut webkit2gtk::ffi::WebKitUserContentManager = ucm.to_glib_none().0;
                    unsafe { webkit2gtk::ffi::webkit_user_content_manager_remove_all_filters(m) };
                }
            }
            apply_rules(&wv, &st);
        }
    }
}

/// Bloqueur activé ou coupé dans les réglages.
pub fn set_rules_enabled(on: bool) {
    RULES_ON.with(|o| o.set(on));
    apply_rules_all();
}

/// Le site affiché par cette vue est-il exclu du blocage ? (vérifié à chaque navigation)
pub fn set_site_blocking(wv: &Wv, on: bool) {
    let st = state(wv);
    st.excluded.set(!on);
    apply_rules(wv, &st);
}

struct Compile {
    id: String,
    json: String,
    done: Box<dyn FnOnce(Result<(), String>)>,
}

fn take_error(err: *mut glib::ffi::GError) -> String {
    if err.is_null() {
        return "erreur inconnue".into();
    }
    unsafe {
        let msg = std::ffi::CStr::from_ptr((*err).message).to_string_lossy().to_string();
        glib::ffi::g_error_free(err);
        msg
    }
}

fn use_rules(f: *mut webkit2gtk::ffi::WebKitUserContentFilter, id: &str) {
    let old = RULES.with(|r| r.replace(f));
    RULES_ID.with(|r| *r.borrow_mut() = id.to_string());
    apply_rules_all();
    if !old.is_null() {
        unsafe { webkit2gtk::ffi::webkit_user_content_filter_unref(old) };
    }
}

unsafe extern "C" fn rules_saved(src: *mut glib::gobject_ffi::GObject, res: *mut gtk::gio::ffi::GAsyncResult, data: glib::ffi::gpointer) {
    let c = unsafe { Box::from_raw(data as *mut Compile) };
    let mut err = std::ptr::null_mut();
    let f = unsafe { webkit2gtk::ffi::webkit_user_content_filter_store_save_finish(src as *mut _, res, &mut err) };
    unsafe { glib::gobject_ffi::g_object_unref(src) };
    if f.is_null() {
        (c.done)(Err(take_error(err)));
    } else {
        use_rules(f, &c.id);
        (c.done)(Ok(()));
    }
}

unsafe extern "C" fn rules_loaded(src: *mut glib::gobject_ffi::GObject, res: *mut gtk::gio::ffi::GAsyncResult, data: glib::ffi::gpointer) {
    let c = unsafe { Box::from_raw(data as *mut Compile) };
    let mut err = std::ptr::null_mut();
    let f = unsafe { webkit2gtk::ffi::webkit_user_content_filter_store_load_finish(src as *mut _, res, &mut err) };
    if !f.is_null() {
        unsafe { glib::gobject_ffi::g_object_unref(src) };
        use_rules(f, &c.id);
        (c.done)(Ok(()));
        return;
    }
    if !err.is_null() {
        unsafe { glib::ffi::g_error_free(err) };
    }
    // pas encore compilées : WebKit les compile une fois, puis les garde sur le disque
    let Ok(id) = std::ffi::CString::new(c.id.clone()) else { return };
    unsafe {
        let bytes = glib::ffi::g_bytes_new(c.json.as_ptr() as *const _, c.json.len());
        webkit2gtk::ffi::webkit_user_content_filter_store_save(src as *mut _, id.as_ptr(), bytes, std::ptr::null_mut(), Some(rules_saved), Box::into_raw(c) as glib::ffi::gpointer);
        glib::ffi::g_bytes_unref(bytes);
    }
}

/// Installe les règles de blocage (JSON WebKit) sur toutes les vues. Les règles compilées sont
/// gardées dans `dir` sous l'identifiant donné : au lancement suivant, elles sont reprises telles quelles.
pub fn install_rules(dir: &std::path::Path, id: &str, json: String, done: impl FnOnce(Result<(), String>) + 'static) {
    if RULES_ID.with(|r| *r.borrow() == id) {
        done(Ok(()));
        return;
    }
    let _ = std::fs::create_dir_all(dir);
    // anciennes listes compilées : remplacées par celle-ci
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if !e.file_name().to_string_lossy().contains(id) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let (Ok(path), Ok(cid)) = (std::ffi::CString::new(dir.to_string_lossy().as_bytes()), std::ffi::CString::new(id)) else {
        done(Err("chemin invalide".into()));
        return;
    };
    let c = Box::new(Compile { id: id.to_string(), json, done: Box::new(done) });
    unsafe {
        let store = webkit2gtk::ffi::webkit_user_content_filter_store_new(path.as_ptr());
        webkit2gtk::ffi::webkit_user_content_filter_store_load(store, cid.as_ptr(), std::ptr::null_mut(), Some(rules_loaded), Box::into_raw(c) as glib::ffi::gpointer);
    }
}

/// À appeler à la création de chaque vue : la messagerie doit exister avant la première page.
pub fn prepare(wv: &Wv) {
    let st = state(wv);
    apply_rules(wv, &st);
    if let Some(ctx) = wv.context() {
        if ctx.favicon_database_directory().is_none() {
            ctx.set_favicon_database_directory(None);
        }
        let port = PROXY_PORT.with(|p| p.get());
        let ck = {
            use glib::translate::ToGlibPtr;
            let p: *mut webkit2gtk::ffi::WebKitWebContext = ctx.to_glib_none().0;
            p as usize
        };
        if port != 0 && PROXIED.with(|s| s.borrow_mut().insert(ck)) {
            if let Some(dm) = ctx.website_data_manager() {
                let uri = format!("http://127.0.0.1:{port}");
                let mut settings = NetworkProxySettings::new(Some(&uri), &["localhost", "127.0.0.0/8", "::1"]);
                dm.set_network_proxy_settings(NetworkProxyMode::Custom, Some(&mut settings));
            }
        }
    }
    // fichier que le moteur ne sait pas afficher (ou envoyé « en pièce jointe ») : téléchargement
    wv.connect_decide_policy(|_, decision, kind| {
        if kind != PolicyDecisionType::Response {
            return false;
        }
        let Some(r) = decision.downcast_ref::<ResponsePolicyDecision>() else { return false };
        let attachment = r
            .response()
            .and_then(|resp| resp.http_headers())
            .and_then(|h| h.one("Content-Disposition"))
            .map(|v| v.trim_start().to_ascii_lowercase().starts_with("attachment"))
            .unwrap_or(false);
        if attachment || !r.is_mime_type_supported() {
            decision.download();
            return true;
        }
        false
    });
}

pub fn on_navigation_starting(wv: &Wv, f: impl FnMut(&Wv, String) + 'static) {
    prepare(wv);
    let f = RefCell::new(f);
    wv.connect_load_changed(move |w, ev| {
        if matches!(ev, LoadEvent::Started | LoadEvent::Redirected) {
            let uri = w.uri().map(|u| u.to_string()).unwrap_or_default();
            (f.borrow_mut())(w, uri);
        }
    });
}

pub fn browser_pid(_wv: &Wv) -> u32 {
    0
}

pub fn memory_low(_wv: &Wv, _low: bool) {}

pub fn on_source_changed(wv: &Wv, f: impl FnMut(String) + 'static) {
    let f = RefCell::new(f);
    wv.connect_uri_notify(move |w| {
        (f.borrow_mut())(w.uri().map(|u| u.to_string()).unwrap_or_default());
    });
}

pub fn on_dom_loaded(wv: &Wv, f: impl FnMut(&Wv) + 'static) {
    let st = state(wv);
    let h: DomFn = Rc::new(RefCell::new(f));
    st.dom.borrow_mut().push(h);
}

pub fn stop(wv: &Wv) {
    wv.stop_loading();
}

/// Icône du site, en image PNG intégrée (`data:`), WebKitGTK ne donnant pas son adresse.
pub fn on_favicon(wv: &Wv, f: impl FnMut(String) + 'static) {
    let f = RefCell::new(f);
    wv.connect_favicon_notify(move |w| {
        let Some(surface) = w.favicon() else { return };
        let Ok(img) = gtk::cairo::ImageSurface::try_from(surface) else { return };
        let (iw, ih) = (img.width(), img.height());
        let Some(pb) = gtk::gdk::pixbuf_get_from_surface(&img, 0, 0, iw, ih) else { return };
        let Ok(png) = pb.save_to_bufferv("png", &[]) else { return };
        if !png.is_empty() && png.len() < 256 * 1024 {
            (f.borrow_mut())(format!("data:image/png;base64,{}", rustngo::util::b64_encode(&png)));
        }
    });
}

pub fn on_audio(wv: &Wv, f: impl FnMut(bool) + 'static) {
    let f = RefCell::new(f);
    wv.connect_is_playing_audio_notify(move |w| (f.borrow_mut())(w.is_playing_audio()));
}

pub fn set_muted(wv: &Wv, muted: bool) {
    wv.set_is_muted(muted);
}

pub struct Keys {
    pub vk: u32,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// Touches de modification enfoncées en ce moment.
pub fn modifiers() -> (bool, bool, bool) {
    let Some(km) = gtk::gdk::Display::default().and_then(|d| gtk::gdk::Keymap::for_display(&d)) else { return (false, false, false) };
    let st = gtk::gdk::ModifierType::from_bits_truncate(km.modifier_state());
    (st.contains(gtk::gdk::ModifierType::CONTROL_MASK), st.contains(gtk::gdk::ModifierType::SHIFT_MASK), st.contains(gtk::gdk::ModifierType::MOD1_MASK))
}

/// Code de touche façon Windows (VK_…), pour que les raccourcis soient décrits une seule fois.
fn vk_of(ev: &gtk::gdk::EventKey) -> u32 {
    use glib::translate::IntoGlib;
    let kv = ev.keyval();
    let raw = kv.into_glib();
    // rangée des chiffres : même touche quelle que soit la disposition (AZERTY : « & é " … »)
    match ev.hardware_keycode() {
        10..=18 => return 0x31 + (ev.hardware_keycode() as u32 - 10),
        19 => return 0x30,
        _ => {}
    }
    if let Some(c) = kv.to_unicode() {
        let c = c.to_ascii_uppercase();
        if c.is_ascii_uppercase() {
            return c as u32;
        }
        match c {
            '+' | '=' => return 0xBB,
            '-' | '_' => return 0xBD,
            ',' => return 0xBC,
            '.' => return 0xBE,
            ' ' => return 0x20,
            _ => {}
        }
    }
    match raw {
        0xffbe..=0xffc9 => 0x70 + (raw - 0xffbe), // F1…F12
        0xff1b => 0x1B,                           // Échap
        0xff09 | 0xfe20 => 0x09,                  // Tab
        0xff0d | 0xff8d => 0x0D,                  // Entrée
        0xff08 => 0x08,
        0xffff => 0x2E,
        0xff50 => 0x24,
        0xff57 => 0x23,
        0xff51 => 0x25,
        0xff52 => 0x26,
        0xff53 => 0x27,
        0xff54 => 0x28,
        0xff55 => 0x21,
        0xff56 => 0x22,
        0xffab => 0x6B, // + du pavé numérique
        0xffad => 0x6D, // - du pavé numérique
        0xffb0..=0xffb9 => 0x60 + (raw - 0xffb0),
        _ => 0,
    }
}

/// Raccourcis clavier quand le focus est dans une page. `f` renvoie vrai si la touche est gérée.
pub fn on_keys(ctl: &Ctl, f: impl FnMut(Keys) -> bool + 'static) {
    let f = RefCell::new(f);
    ctl.connect_key_press_event(move |_, ev| {
        let vk = vk_of(ev);
        if vk == 0 {
            return glib::Propagation::Proceed;
        }
        let st = ev.state();
        let k = Keys {
            vk,
            ctrl: st.contains(gtk::gdk::ModifierType::CONTROL_MASK),
            shift: st.contains(gtk::gdk::ModifierType::SHIFT_MASK),
            alt: st.contains(gtk::gdk::ModifierType::MOD1_MASK),
        };
        if (f.borrow_mut())(k) {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
}

pub static RAW_REQUESTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static RAW_RESPONSES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

const SEC_HEADERS: &[&str] = &["server", "x-powered-by", "x-aspnet-version", "strict-transport-security", "content-security-policy", "x-frame-options", "x-content-type-options"];

/// En-têtes de sécurité de la page principale (analyse passive).
pub fn on_response(wv: &Wv, f: impl Fn(&str, Vec<(String, String)>) + 'static) {
    wv.connect_load_changed(move |w, ev| {
        if ev != LoadEvent::Committed {
            return;
        }
        RAW_RESPONSES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some(res) = w.main_resource() else { return };
        let Some(resp) = res.response() else { return };
        let uri = resp.uri().map(|u| u.to_string()).unwrap_or_default();
        if !uri.starts_with("http") {
            return;
        }
        let mut out = Vec::new();
        if let Some(h) = resp.http_headers() {
            for name in SEC_HEADERS {
                if let Some(v) = h.one(name) {
                    out.push((name.to_string(), v.to_string()));
                }
            }
        }
        f(&uri, out);
    });
}

pub enum Verdict {
    Allow,
    Block,
    #[allow(dead_code)]
    Replace(String, Vec<u8>),
}

/// WebKitGTK ne laisse pas l'application juger chaque requête : sous Linux, le blocage passe par
/// le filtre réseau local (mandataire sur 127.0.0.1) et par les scripts de masquage.
/// Les requêtes vues sont tout de même comptées, sans décision.
/// Type de requête deviné d'après l'adresse (WebKitGTK ne le donne pas).
fn guess_type(u: &str) -> &'static str {
    let path = u.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
    let ext = path.rsplit('/').next().and_then(|f| f.rsplit_once('.')).map(|(_, e)| e).unwrap_or("");
    match ext {
        "js" | "mjs" => "script",
        "css" => "stylesheet",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "svg" | "ico" => "image",
        "woff" | "woff2" | "ttf" | "otf" => "font",
        "mp4" | "webm" | "m3u8" | "mp3" | "ts" => "media",
        _ => "other",
    }
}

/// Les requêtes sont bloquées par les règles WebKit avant même de partir, sans que WebKit le signale :
/// les éléments de la page qui n'ont pas pu se charger (images, scripts, cadres) sont remontés par la
/// page, et `f` les compte s'ils correspondent à une règle de blocage (statistiques, compteur de l'onglet).
pub fn on_resource(wv: &Wv, _env: Env, _images: bool, f: impl Fn(&str, &'static str, Option<&str>) -> Verdict + 'static) -> String {
    wv.connect_resource_load_started(|_, _, req| {
        if req.uri().map(|u| u.starts_with("http")).unwrap_or(false) {
            RAW_REQUESTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    });
    *state(wv).blk.borrow_mut() = Some(Rc::new(move |u: &str| {
        let _ = f(u, guess_type(u), None);
    }));
    "WebKitGTK : règles de blocage WebKit et filtre réseau local".into()
}

/// Exécute un script dans la page principale ; `cb` reçoit le résultat en JSON.
pub fn exec(wv: &Wv, js: &str, cb: impl FnOnce(Option<String>) + 'static) {
    let js = bridge(js);
    wv.evaluate_javascript(&js, None, None, None::<&gtk::gio::Cancellable>, move |res| {
        cb(res.ok().map(|v| javascriptcore::ValueExt::to_json(&v, 0).map(|s| s.to_string()).unwrap_or_else(|| "null".into())));
    });
}

pub fn exec_quiet(wv: &Wv, js: &str) {
    exec(wv, js, |_| {});
}

/// Script exécuté au début de chaque document (tous les cadres) ; `cb` reçoit son identifiant.
pub fn add_doc_script(wv: &Wv, js: &str, cb: impl FnOnce(Option<String>) + 'static) {
    let st = state(wv);
    let Some(ucm) = wv.user_content_manager() else {
        cb(None);
        return;
    };
    let script = UserScript::new(&bridge(js), UserContentInjectedFrames::AllFrames, UserScriptInjectionTime::Start, &[], &[]);
    ucm.add_script(&script);
    let n = st.next.get() + 1;
    st.next.set(n);
    let id = format!("s{n}");
    st.scripts.borrow_mut().insert(id.clone(), script);
    cb(Some(id));
}

pub fn remove_doc_script(wv: &Wv, id: &str) {
    let st = state(wv);
    let Some(script) = st.scripts.borrow_mut().remove(id) else { return };
    if let Some(ucm) = wv.user_content_manager() {
        ucm.remove_script(&script);
    }
}

pub fn try_suspend(_wv: &Wv) {}

/// Thème clair/sombre demandé aux pages (prefers-color-scheme suit le thème GTK de l'appli).
pub fn set_color_scheme(_wv: &Wv, scheme: &str) {
    if let Some(s) = gtk::Settings::default() {
        let dark = match scheme {
            "dark" => true,
            "light" => false,
            _ => super::sys::windows_dark(),
        };
        if s.is_gtk_application_prefer_dark_theme() != dark {
            s.set_gtk_application_prefer_dark_theme(dark);
        }
    }
}

/// Protection contre le pistage intelligent de WebKit (ITP) : désactivée seulement sur « off ».
pub fn set_tracking_prevention(wv: &Wv, level: &str) {
    if let Some(dm) = wv.website_data_manager() {
        dm.set_itp_enabled(level != "off");
    }
}

pub const DATA_CACHE: i32 = 1;
pub const DATA_SITES: i32 = 2;
/// L'historique est tenu par RustNgo lui-même (rien à effacer côté WebKit).
pub const DATA_HISTORY: i32 = 4;

/// Efface les données des sites. WebKit efface ce qui a changé depuis `from_s` (secondes Unix).
pub fn clear_data(wv: &Wv, kinds: i32, from_s: f64, _to_s: f64, done: impl FnOnce(bool) + 'static) {
    let Some(dm) = wv.website_data_manager() else {
        done(false);
        return;
    };
    let mut types = WebsiteDataTypes::empty();
    if kinds & DATA_CACHE != 0 {
        types |= WebsiteDataTypes::DISK_CACHE | WebsiteDataTypes::MEMORY_CACHE | WebsiteDataTypes::OFFLINE_APPLICATION_CACHE | WebsiteDataTypes::DOM_CACHE;
    }
    if kinds & DATA_SITES != 0 {
        types |= WebsiteDataTypes::ALL;
    }
    if types.is_empty() {
        done(true);
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let span = if from_s <= 0.0 { 0 } else { ((now - from_s).max(0.0) * 1_000_000.0) as i64 };
    // la réponse arrive sur le fil de l'interface : la garde permet de passer `done` (non Send)
    let done = glib::thread_guard::ThreadGuard::new(done);
    webkit2gtk::WebsiteDataManagerExtManual::clear(&dm, types, glib::TimeSpan(span), None::<&gtk::gio::Cancellable>, move |r| (done.into_inner())(r.is_ok()));
}

pub type DlOp = webkit2gtk::Download;

pub enum DlEvent {
    Start { url: String, path: String, total: u64 },
    /// Paquet d'extension de Chrome (jamais émis sous Linux)
    #[allow(dead_code)]
    Crx { url: String, path: String },
    Progress { received: u64, total: u64 },
    /// 0 = en cours, 1 = interrompu, 2 = terminé ; `why` : 0 aucune raison, 1 annulé, 3 autre
    State { state: i32, path: String, why: i32, resumable: bool },
}

struct DlRoute {
    register: Box<dyn Fn(DlOp) -> u64>,
    events: Rc<dyn Fn(u64, DlEvent)>,
}

/// Nom libre dans le dossier Téléchargements : « fichier.pdf », « fichier (2).pdf »…
fn free_path(name: &str) -> std::path::PathBuf {
    let dir = super::sys::downloads_dir();
    let _ = std::fs::create_dir_all(&dir);
    let clean: String = name.chars().map(|c| if c == '/' || c == '\0' { '_' } else { c }).collect();
    let clean = if clean.trim().is_empty() || clean == "." || clean == ".." { "telechargement".to_string() } else { clean };
    let first = dir.join(&clean);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match clean.rfind('.') {
        Some(i) if i > 0 => (&clean[..i], &clean[i..]),
        _ => (clean.as_str(), ""),
    };
    (2..1000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Prend en charge les téléchargements et remonte leur progression (pas de pause sous WebKitGTK).
pub fn on_download(wv: &Wv, register: impl Fn(DlOp) -> u64 + 'static, events: impl Fn(u64, DlEvent) + Clone + 'static) {
    let k = key(wv);
    DL_ROUTES.with(|m| m.borrow_mut().insert(k, Rc::new(DlRoute { register: Box::new(register), events: Rc::new(events) })));
    let Some(ctx) = wv.context() else { return };
    let ck = {
        use glib::translate::ToGlibPtr;
        let p: *mut webkit2gtk::ffi::WebKitWebContext = ctx.to_glib_none().0;
        p as usize
    };
    if !DL_CONTEXTS.with(|s| s.borrow_mut().insert(ck)) {
        return;
    }
    ctx.connect_download_started(move |_, dl| {
        let Some(route) = dl.web_view().and_then(|w| DL_ROUTES.with(|m| m.borrow().get(&key(&w)).cloned())) else { return };
        let id = Rc::new(Cell::new(0u64));
        let failed = Rc::new(Cell::new(false));
        let last = Rc::new(Cell::new(std::time::Instant::now()));
        // emplacement : RustNgo le choisit quand WebKit le demande (nom libre dans Téléchargements) ;
        // pour un fichier que la page ne sait pas afficher, WebKit le range lui-même dans Téléchargements
        dl.connect_decide_destination(|d, suggested| {
            let path = free_path(suggested);
            match glib::filename_to_uri(&path, None) {
                Ok(uri) => {
                    d.set_destination(&uri);
                    true
                }
                Err(_) => false,
            }
        });
        // le fichier est créé : le téléchargement apparaît dans RustNgo
        {
            let (route, id) = (route.clone(), id.clone());
            dl.connect_created_destination(move |d, dest| {
                if id.get() != 0 {
                    return;
                }
                let path = glib::filename_from_uri(dest).map(|(p, _)| p.to_string_lossy().to_string()).unwrap_or_else(|_| dest.to_string());
                let url = d.request().and_then(|r| r.uri()).map(|u| u.to_string()).unwrap_or_default();
                let total = d.response().map(|r| r.content_length()).unwrap_or(0);
                let n = (route.register)(d.clone());
                id.set(n);
                (route.events)(n, DlEvent::Start { url, path, total });
            });
        }
        {
            let (route, id, last) = (route.clone(), id.clone(), last.clone());
            dl.connect_received_data(move |d, _| {
                if id.get() == 0 || last.get().elapsed() < std::time::Duration::from_millis(150) {
                    return;
                }
                last.set(std::time::Instant::now());
                let total = d.response().map(|r| r.content_length()).unwrap_or(0);
                (route.events)(id.get(), DlEvent::Progress { received: d.received_data_length(), total });
            });
        }
        let path_of = |d: &DlOp| d.destination().and_then(|u| glib::filename_from_uri(&u).ok()).map(|(p, _)| p.to_string_lossy().to_string()).unwrap_or_default();
        {
            let (route, id, failed) = (route.clone(), id.clone(), failed.clone());
            dl.connect_failed(move |d, err| {
                failed.set(true);
                if id.get() == 0 {
                    return;
                }
                let why = if err.matches(webkit2gtk::DownloadError::CancelledByUser) { 1 } else { 3 };
                (route.events)(id.get(), DlEvent::State { state: 1, path: path_of(d), why, resumable: false });
            });
        }
        dl.connect_finished(move |d| {
            if failed.get() || id.get() == 0 {
                return;
            }
            let total = d.received_data_length();
            (route.events)(id.get(), DlEvent::Progress { received: total, total });
            (route.events)(id.get(), DlEvent::State { state: 2, path: path_of(d), why: 0, resumable: false });
        });
    });
}

pub fn cancel_download(op: &DlOp) {
    op.cancel();
}

/// WebKitGTK ne sait pas mettre un téléchargement en pause.
pub fn pause_download(_op: &DlOp) {}

pub fn resume_download(_op: &DlOp) -> bool {
    false
}

pub fn on_fullscreen(wv: &Wv, f: impl FnMut(bool) + 'static) {
    let f = Rc::new(RefCell::new(f));
    let f2 = f.clone();
    wv.connect_enter_fullscreen(move |_| {
        (f.borrow_mut())(true);
        false
    });
    wv.connect_leave_fullscreen(move |_| {
        (f2.borrow_mut())(false);
        false
    });
}

/// Messages envoyés par les pages avec `window.__rngwv.postMessage` : (adresse de la page, texte).
pub fn on_web_message(wv: &Wv, f: impl Fn(String, String) + 'static) {
    let st = state(wv);
    st.msg.borrow_mut().push(Rc::new(f));
}

/// Message de RustNgo vers la page (événement « message » de `window.__rngwv`).
pub fn post_string(wv: &Wv, s: &str) {
    let arg = serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into());
    let js = format!("window.__rngdeliver && window.__rngdeliver({arg})");
    wv.evaluate_javascript(&js, None, None, None::<&gtk::gio::Cancellable>, |_| {});
}

/// Images reçues par la page (traduction des scans) : indisponible sous WebKitGTK.
pub fn on_image_response(_wv: &Wv, _want: impl Fn() -> bool + 'static, _f: impl Fn(String, Vec<u8>) + 'static) -> Option<i64> {
    None
}

pub fn off_image_response(_wv: &Wv, _token: i64) {}

pub fn on_lost_focus(_ctl: &Ctl, _f: impl Fn() + 'static) {}

pub fn on_zoom(ctl: &Ctl, f: impl Fn(f64) + 'static) {
    ctl.connect_zoom_level_notify(move |w| f(w.zoom_level()));
}

fn report_find(st: &St) {
    let cb = st.find.borrow().clone();
    if let Some(cb) = cb {
        cb(st.find_idx.get(), st.find_n.get());
    }
}

/// Recherche dans la page : WebKit donne le nombre de résultats, RustNgo suit la position.
pub fn on_find(wv: &Wv, f: impl Fn(i32, i32) + 'static) {
    let st = state(wv);
    *st.find.borrow_mut() = Some(Rc::new(f));
    let Some(fc) = wv.find_controller() else { return };
    let weak = Rc::downgrade(&st);
    fc.connect_counted_matches(move |_, n| {
        if let Some(st) = weak.upgrade() {
            st.find_n.set(n as i32);
            if n == 0 {
                st.find_idx.set(0);
            } else if st.find_idx.get() == 0 {
                st.find_idx.set(1);
            }
            report_find(&st);
        }
    });
    let weak = Rc::downgrade(&st);
    fc.connect_failed_to_find_text(move |_| {
        if let Some(st) = weak.upgrade() {
            st.find_idx.set(0);
            st.find_n.set(0);
            report_find(&st);
        }
    });
}

pub fn find_start(wv: &Wv, _env: &Env, term: &str, case: bool) -> bool {
    let Some(fc) = wv.find_controller() else { return false };
    let st = state(wv);
    st.find_idx.set(0);
    st.find_n.set(0);
    let mut opts = FindOptions::WRAP_AROUND;
    if !case {
        opts |= FindOptions::CASE_INSENSITIVE;
    }
    fc.search(term, opts.bits(), 1000);
    fc.count_matches(term, opts.bits(), 1000);
    true
}

pub fn find_next(wv: &Wv, forward: bool) {
    let Some(fc) = wv.find_controller() else { return };
    let st = state(wv);
    let n = st.find_n.get();
    if forward {
        fc.search_next();
        if n > 0 {
            st.find_idx.set(st.find_idx.get() % n + 1);
        }
    } else {
        fc.search_previous();
        if n > 0 {
            st.find_idx.set(if st.find_idx.get() <= 1 { n } else { st.find_idx.get() - 1 });
        }
    }
    report_find(&st);
}

pub fn find_stop(wv: &Wv) {
    if let Some(fc) = wv.find_controller() {
        fc.search_finish();
    }
    let st = state(wv);
    st.find_idx.set(0);
    st.find_n.set(0);
}

/// Protocole DevTools : propre à Chromium. Sans réponse, les actions de Claude passent par le
/// JavaScript de la page (solution de repli déjà prévue).
pub fn cdp(_wv: &Wv, _method: &str, _params: &str, cb: impl FnOnce(Option<String>) + 'static) {
    cb(None);
}

// ------------------------------------------------------------------ extensions (Windows seulement)

/// WebKitGTK ne charge pas les extensions de Chrome : la page des extensions le dit.
pub fn ext_add(_wv: &Wv, _dir: &std::path::Path, done: impl FnOnce(Result<(String, String), String>) + 'static) {
    done(Err(rustngo::i18n::tr("les extensions de Chrome ne marchent que sous Windows")));
}

pub fn ext_list(_wv: &Wv, done: impl FnOnce(Vec<(String, String, bool)>) + 'static) {
    done(Vec::new());
}

pub fn ext_act(_wv: &Wv, _id: &str, _act: ExtAct) {}

#[derive(Debug, Clone, Copy)]
pub enum ExtAct {
    Enable(bool),
    Remove,
}
