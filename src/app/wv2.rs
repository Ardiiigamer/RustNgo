//! Petites enveloppes autour des API COM de WebView2 non couvertes par wry.

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{Interface, BOOL, HSTRING, PWSTR};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};

pub type Wv = ICoreWebView2;

fn h(s: &str) -> HSTRING {
    HSTRING::from(s)
}

/// Début de navigation de la page principale (l'expéditeur est passé pour éviter les cycles de références).
pub fn on_navigation_starting(wv: &Wv, mut f: impl FnMut(&Wv, String) + 'static) {
    let mut token = 0i64;
    unsafe {
        let _ = wv.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |sender, args| {
                if let (Some(sender), Some(args)) = (sender, args) {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    f(&sender, take_pwstr(uri));
                }
                Ok(())
            })),
            &mut token,
        );
    }
}

/// Numéro du processus principal WebView2 (« Gestionnaire WebView2 » dans le Gestionnaire des tâches).
pub fn browser_pid(wv: &Wv) -> u32 {
    let mut pid = 0u32;
    unsafe {
        let _ = wv.BrowserProcessId(&mut pid);
    }
    pid
}

/// Onglet caché : WebView2 réduit la mémoire qu'il garde (sans mettre l'onglet en veille).
pub fn memory_low(wv: &Wv, low: bool) {
    unsafe {
        if let Ok(w) = wv.cast::<ICoreWebView2_19>() {
            let _ = w.SetMemoryUsageTargetLevel(if low { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL });
        }
    }
}

/// L'adresse affichée change (navigation classique ou page « application » qui change d'URL).
pub fn on_source_changed(wv: &Wv, mut f: impl FnMut(String) + 'static) {
    let mut token = 0i64;
    unsafe {
        let _ = wv.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(sender) = sender {
                    let mut uri = PWSTR::null();
                    sender.Source(&mut uri)?;
                    f(take_pwstr(uri));
                }
                Ok(())
            })),
            &mut token,
        );
    }
}

pub fn on_dom_loaded(wv: &Wv, mut f: impl FnMut(&Wv) + 'static) {
    let mut token = 0i64;
    if let Ok(wv2) = wv.cast::<ICoreWebView2_2>() {
        unsafe {
            let _ = wv2.add_DOMContentLoaded(
                &DOMContentLoadedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(sender) = sender {
                        f(&sender);
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
    }
}

pub fn stop(wv: &Wv) {
    unsafe {
        let _ = wv.Stop();
    }
}

pub fn on_favicon(wv: &Wv, mut f: impl FnMut(String) + 'static) {
    let mut token = 0i64;
    if let Ok(w15) = wv.cast::<ICoreWebView2_15>() {
        unsafe {
            let _ = w15.add_FaviconChanged(
                &FaviconChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(s) = sender.and_then(|s| s.cast::<ICoreWebView2_15>().ok()) {
                        let mut uri = PWSTR::null();
                        s.FaviconUri(&mut uri)?;
                        f(take_pwstr(uri));
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
    }
}

pub fn on_audio(wv: &Wv, mut f: impl FnMut(bool) + 'static) {
    let mut token = 0i64;
    if let Ok(w8) = wv.cast::<ICoreWebView2_8>() {
        unsafe {
            let _ = w8.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(s) = sender.and_then(|s| s.cast::<ICoreWebView2_8>().ok()) {
                        let mut b = BOOL::default();
                        s.IsDocumentPlayingAudio(&mut b)?;
                        f(b.as_bool());
                    }
                    Ok(())
                })),
                &mut token,
            );
        }
    }
}

pub fn set_muted(wv: &Wv, muted: bool) {
    if let Ok(w8) = wv.cast::<ICoreWebView2_8>() {
        unsafe {
            let _ = w8.SetIsMuted(muted);
        }
    }
}

pub struct Keys {
    pub vk: u32,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

pub fn modifiers() -> (bool, bool, bool) {
    unsafe {
        (
            GetKeyState(VK_CONTROL.0 as i32) < 0,
            GetKeyState(VK_SHIFT.0 as i32) < 0,
            GetKeyState(VK_MENU.0 as i32) < 0,
        )
    }
}

/// Raccourcis clavier quand le focus est dans une page. `f` renvoie vrai si la touche est gérée.
pub fn on_keys(ctrl: &ICoreWebView2Controller, mut f: impl FnMut(Keys) -> bool + 'static) {
    let mut token = 0i64;
    unsafe {
        let _ = ctrl.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                    args.KeyEventKind(&mut kind)?;
                    if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN {
                        let mut vk = 0u32;
                        args.VirtualKey(&mut vk)?;
                        let (c, s, a) = modifiers();
                        if f(Keys { vk, ctrl: c, shift: s, alt: a }) {
                            args.SetHandled(true)?;
                        }
                    }
                }
                Ok(())
            })),
            &mut token,
        );
    }
}

pub fn context_type(ctx: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match ctx {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "document",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        _ => "other",
    }
}

/// Nombre total d'appels reçus du moteur (diagnostic).
pub static RAW_REQUESTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static RAW_RESPONSES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Compte les réponses réseau reçues par la page (diagnostic : les événements réseau arrivent-ils ?).
/// En-têtes utiles au contrôle de sécurité (logiciel serveur, protections déclarées)
const SEC_HEADERS: &[&str] = &["server", "x-powered-by", "x-aspnet-version", "strict-transport-security", "content-security-policy", "x-frame-options", "x-content-type-options"];

/// Réponses reçues : compteur de diagnostic + en-têtes de chaque document (pour le contrôle de sécurité).
pub fn on_response(wv: &Wv, f: impl Fn(&str, Vec<(String, String)>) + 'static) {
    if let Ok(w2) = wv.cast::<ICoreWebView2_2>() {
        let mut token = 0i64;
        unsafe {
            let _ = w2.add_WebResourceResponseReceived(
                &WebResourceResponseReceivedEventHandler::create(Box::new(move |_, args| {
                    RAW_RESPONSES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(args) = args else { return Ok(()) };
                    let req = args.Request()?;
                    let mut uri = PWSTR::null();
                    req.Uri(&mut uri)?;
                    let uri = take_pwstr(uri);
                    if !uri.starts_with("http") {
                        return Ok(());
                    }
                    let resp = args.Response()?;
                    let headers = resp.Headers()?;
                    let mut out = Vec::new();
                    for name in SEC_HEADERS {
                        let mut has = windows::core::BOOL::default();
                        if headers.Contains(&h(name), &mut has).is_ok() && has.as_bool() {
                            let mut v = PWSTR::null();
                            if headers.GetHeader(&h(name), &mut v).is_ok() {
                                out.push((name.to_string(), take_pwstr(v)));
                            }
                        }
                    }
                    f(&uri, out);
                    Ok(())
                })),
                &mut token,
            );
        }
    }
}

pub enum Verdict {
    Allow,
    Block,
    Replace(String, Vec<u8>),
}

/// Intercepte les requêtes de la page (bloqueur). Sans `images`, les images, médias et polices
/// ne font pas l'aller-retour vers RustNgo (pages plus rapides sur les petits PC).
/// Renvoie un petit compte rendu pour le journal de diagnostic.
/// `f(adresse, type, page qui demande)` : la page qui demande vient de l'en-tête Referer
/// (le lecteur intégré dans une iframe, et non la page principale), quand il est présent.
pub fn on_resource(wv: &Wv, env: ICoreWebView2Environment, images: bool, f: impl Fn(&str, &'static str, Option<&str>) -> Verdict + 'static) -> String {
    let mut report = String::new();
    unsafe {
        let contexts: &[COREWEBVIEW2_WEB_RESOURCE_CONTEXT] = if images {
            &[COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL]
        } else {
            &[
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_EVENT_SOURCE,
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER,
            ]
        };
        let w22 = wv.cast::<ICoreWebView2_22>().ok();
        let mut ok = 0;
        for c in contexts {
            // Nouvelle API : couvre aussi les iframes et les « service workers » (pubs push).
            let r = match &w22 {
                Some(w) => w.AddWebResourceRequestedFilterWithRequestSourceKinds(&h("*"), *c, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL),
                None => wv.AddWebResourceRequestedFilter(&h("*"), *c),
            };
            match r {
                Ok(()) => ok += 1,
                Err(e) => {
                    // repli sur l'ancienne API, sans jamais abandonner
                    if wv.AddWebResourceRequestedFilter(&h("*"), *c).is_ok() {
                        ok += 1;
                    } else {
                        report.push_str(&format!(" filtre {:?} refusé ({e})", c.0));
                    }
                }
            }
        }
        // Filtres explicites en plus de « * » (contournement d'un défaut connu sur les vues secondaires)
        for pat in ["http://*", "https://*"] {
            let r = match &w22 {
                Some(w) => w.AddWebResourceRequestedFilterWithRequestSourceKinds(&h(pat), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL),
                None => wv.AddWebResourceRequestedFilter(&h(pat), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL),
            };
            if r.is_err() {
                report.push_str(&format!(" filtre {pat} refusé"));
            }
        }
        report.insert_str(0, &format!("filtres {ok}/{} (API {})", contexts.len(), if w22.is_some() { "22" } else { "ancienne" }));
        let mut token = 0i64;
        let r = wv.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                RAW_REQUESTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(args) = args else { return Ok(()) };
                let req = args.Request()?;
                let mut uri = PWSTR::null();
                req.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                args.ResourceContext(&mut ctx)?;
                let referer = req.Headers().ok().and_then(|hd| {
                    let mut v = PWSTR::null();
                    hd.GetHeader(&h("Referer"), &mut v).ok().map(|_| take_pwstr(v))
                });
                match f(&uri, context_type(ctx), referer.as_deref()) {
                    Verdict::Allow => {}
                    Verdict::Block => {
                        let resp = env.CreateWebResourceResponse(None, 403, &h("Blocked"), &h(""))?;
                        args.SetResponse(&resp)?;
                    }
                    Verdict::Replace(mime, body) => {
                        let stream = windows::Win32::UI::Shell::SHCreateMemStream(Some(&body));
                        let headers = format!("Content-Type: {mime}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store");
                        let resp = env.CreateWebResourceResponse(stream.as_ref(), 200, &h("OK"), &h(&headers))?;
                        args.SetResponse(&resp)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        );
        if let Err(e) = r {
            report.push_str(&format!(" | gestionnaire refusé ({e})"));
        }
    }
    report
}

pub fn exec(wv: &Wv, js: &str, cb: impl FnOnce(Option<String>) + 'static) {
    unsafe {
        let r = wv.ExecuteScript(
            &h(js),
            &ExecuteScriptCompletedHandler::create(Box::new(move |res, json| {
                cb(res.ok().map(|_| json));
                Ok(())
            })),
        );
        if r.is_err() {
            // cb a été déplacé dans le gestionnaire : rien à faire
        }
    }
}

pub fn exec_quiet(wv: &Wv, js: &str) {
    exec(wv, js, |_| {});
}

pub fn add_doc_script(wv: &Wv, js: &str, cb: impl FnOnce(Option<String>) + 'static) {
    unsafe {
        let _ = wv.AddScriptToExecuteOnDocumentCreated(
            &h(js),
            &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |res, id| {
                cb(res.ok().map(|_| id));
                Ok(())
            })),
        );
    }
}

pub fn remove_doc_script(wv: &Wv, id: &str) {
    unsafe {
        let _ = wv.RemoveScriptToExecuteOnDocumentCreated(&h(id));
    }
}

pub fn try_suspend(wv: &Wv) {
    if let Ok(w3) = wv.cast::<ICoreWebView2_3>() {
        unsafe {
            let _ = w3.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))));
        }
    }
}

pub fn profile(wv: &Wv) -> Option<ICoreWebView2Profile> {
    unsafe { wv.cast::<ICoreWebView2_13>().ok()?.Profile().ok() }
}

/// Thème demandé aux sites (« prefers-color-scheme ») : "dark", "light" ou automatique (Windows).
pub fn set_color_scheme(wv: &Wv, scheme: &str) {
    let v = match scheme {
        "dark" => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
        "light" => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
        _ => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
    };
    if let Some(p) = profile(wv) {
        unsafe {
            let _ = p.SetPreferredColorScheme(v);
        }
    }
}

pub fn set_tracking_prevention(wv: &Wv, level: &str) {
    let lvl = match level {
        "off" => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE,
        "strict" => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT,
        _ => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED,
    };
    if let Some(p3) = profile(wv).and_then(|p| p.cast::<ICoreWebView2Profile3>().ok()) {
        unsafe {
            let _ = p3.SetPreferredTrackingPreventionLevel(lvl);
        }
    }
}

pub const DATA_CACHE: i32 = COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0 | COREWEBVIEW2_BROWSING_DATA_KINDS_CACHE_STORAGE.0;
pub const DATA_SITES: i32 = COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE.0;
pub const DATA_HISTORY: i32 = COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY.0 | COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY.0;

/// Efface des données de navigation dans un intervalle (secondes depuis 1970).
pub fn clear_data(wv: &Wv, kinds: i32, from_s: f64, to_s: f64, done: impl FnOnce(bool) + 'static) {
    let Some(p2) = profile(wv).and_then(|p| p.cast::<ICoreWebView2Profile2>().ok()) else {
        done(false);
        return;
    };
    unsafe {
        let _ = p2.ClearBrowsingDataInTimeRange(
            COREWEBVIEW2_BROWSING_DATA_KINDS(kinds),
            from_s,
            to_s,
            &ClearBrowsingDataCompletedHandler::create(Box::new(move |res| {
                done(res.is_ok());
                Ok(())
            })),
        );
    }
}

// ------------------------------------------------------------- Téléchargements

pub type DlOp = ICoreWebView2DownloadOperation;

pub enum DlEvent {
    Start { url: String, path: String, total: u64 },
    /// Paquet d'extension (.crx) lancé par le bouton d'une boutique : pas de téléchargement, RustNgo l'installe
    Crx { url: String, path: String },
    Progress { received: u64, total: u64 },
    /// 0 = en cours, 1 = interrompu, 2 = terminé ; `why` : 0 aucune raison, 1 annulé par
    /// l'utilisateur, 2 mis en pause, 3 autre (réseau, serveur, disque…) ; `resumable` : reprise possible
    State { state: i32, path: String, why: i32, resumable: bool },
}

fn op_numbers(op: &DlOp) -> (u64, u64) {
    let (mut r, mut t) = (0i64, 0i64);
    unsafe {
        let _ = op.BytesReceived(&mut r);
        let _ = op.TotalBytesToReceive(&mut t);
    }
    (r.max(0) as u64, t.max(0) as u64)
}

/// Prend en charge les téléchargements (pas de fenêtre Edge) et remonte leur progression.
/// `register` reçoit l'opération et renvoie son identifiant.
pub fn on_download(
    wv: &Wv,
    register: impl Fn(DlOp) -> u64 + 'static,
    events: impl Fn(u64, DlEvent) + Clone + 'static,
) {
    let Ok(w4) = wv.cast::<ICoreWebView2_4>() else { return };
    let mut token = 0i64;
    unsafe {
        let _ = w4.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let op = args.DownloadOperation()?;
                args.SetHandled(true)?;
                let mut uri = PWSTR::null();
                op.Uri(&mut uri)?;
                let mut path = PWSTR::null();
                args.ResultFilePath(&mut path)?;
                let (url, path) = (take_pwstr(uri), take_pwstr(path));
                if rustngo::extensions::is_crx_download(&url, &path) {
                    // WebView2 bloque ces fichiers (0 octet, sans fin) : on annule et RustNgo installe l'extension
                    args.SetCancel(true)?;
                    events(0, DlEvent::Crx { url, path });
                    return Ok(());
                }
                let (_, total) = op_numbers(&op);
                let id = register(op.clone());
                events(id, DlEvent::Start { url, path, total });

                let ev = events.clone();
                let mut t1 = 0i64;
                op.add_BytesReceivedChanged(
                    &BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
                        if let Some(op) = op {
                            let (received, total) = op_numbers(&op);
                            ev(id, DlEvent::Progress { received, total });
                        }
                        Ok(())
                    })),
                    &mut t1,
                )?;
                let ev = events.clone();
                let mut t2 = 0i64;
                op.add_StateChanged(
                    &StateChangedEventHandler::create(Box::new(move |op, _| {
                        if let Some(op) = op {
                            let mut st = COREWEBVIEW2_DOWNLOAD_STATE::default();
                            op.State(&mut st)?;
                            let mut p = PWSTR::null();
                            op.ResultFilePath(&mut p)?;
                            let state = if st == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
                                2
                            } else if st == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
                                1
                            } else {
                                0
                            };
                            let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
                            let _ = op.InterruptReason(&mut reason);
                            let why = if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE {
                                0
                            } else if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED || reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_SHUTDOWN {
                                1
                            } else if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED {
                                2
                            } else {
                                3
                            };
                            let mut can = BOOL::default();
                            let _ = op.CanResume(&mut can);
                            ev(id, DlEvent::State { state, path: take_pwstr(p), why, resumable: can.as_bool() });
                        }
                        Ok(())
                    })),
                    &mut t2,
                )?;
                Ok(())
            })),
            &mut token,
        );
    }
}

pub fn cancel_download(op: &DlOp) {
    unsafe {
        let _ = op.Cancel();
    }
}

pub fn pause_download(op: &DlOp) {
    unsafe {
        let _ = op.Pause();
    }
}

/// Reprend un téléchargement en pause ou coupé (réseau) là où il s'était arrêté.
pub fn resume_download(op: &DlOp) -> bool {
    unsafe { op.Resume().is_ok() }
}

/// Vrai plein écran : prévient quand la page (vidéo, jeu) passe en plein écran ou en sort.
pub fn on_fullscreen(wv: &Wv, mut f: impl FnMut(bool) + 'static) {
    let mut token = 0i64;
    unsafe {
        let _ = wv.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(s) = sender {
                    let mut b = BOOL::default();
                    s.ContainsFullScreenElement(&mut b)?;
                    f(b.as_bool());
                }
                Ok(())
            })),
            &mut token,
        );
    }
}

/// Messages envoyés par la page principale (`chrome.webview.postMessage`) : (adresse de la page, texte).
/// Sert à la page intégrée « Vols », qui vérifie en plus un jeton propre à la session.
pub fn on_web_message(wv: &Wv, f: impl Fn(String, String) + 'static) {
    let mut token = 0i64;
    unsafe {
        let _ = wv.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut src = PWSTR::null();
                args.Source(&mut src)?;
                let src = take_pwstr(src);
                let mut msg = PWSTR::null();
                if args.TryGetWebMessageAsString(&mut msg).is_ok() {
                    f(src, take_pwstr(msg));
                }
                Ok(())
            })),
            &mut token,
        );
    }
}

/// Envoie un texte à la page (reçu par `chrome.webview.addEventListener('message', …)`).
pub fn post_string(wv: &Wv, s: &str) {
    unsafe {
        let _ = wv.PostWebMessageAsString(&h(s));
    }
}


/// Images reçues par la page, récupérées sans les retélécharger (traduction des scans).
/// `want()` dit si l'onglet en a besoin ; `f(adresse, octets)` les reçoit.
pub fn on_image_response(wv: &Wv, want: impl Fn() -> bool + 'static, f: impl Fn(String, Vec<u8>) + 'static) -> Option<i64> {
    unsafe {
        let Ok(w2) = wv.cast::<ICoreWebView2_2>() else { return None };
        let f = std::rc::Rc::new(f);
        let mut token = 0i64;
        let _ = w2.add_WebResourceResponseReceived(
            &WebResourceResponseReceivedEventHandler::create(Box::new(move |_, args| {
                if !want() {
                    return Ok(());
                }
                let Some(args) = args else { return Ok(()) };
                let resp = args.Response()?;
                let mut status = 0i32;
                resp.StatusCode(&mut status)?;
                if status != 200 {
                    return Ok(());
                }
                let mut uri = PWSTR::null();
                args.Request()?.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                // type de contenu (en-tête parfois en minuscules), sinon d'après l'extension
                let headers = resp.Headers()?;
                let mut ct = String::new();
                for name in ["Content-Type", "content-type"] {
                    let mut p = PWSTR::null();
                    if headers.GetHeader(&h(name), &mut p).is_ok() {
                        ct = take_pwstr(p).to_ascii_lowercase();
                        break;
                    }
                }
                let path = uri.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
                let by_ext = [".jpg", ".jpeg", ".png", ".webp", ".avif"].iter().any(|e| path.ends_with(e));
                let image = if ct.is_empty() || ct.starts_with("application/octet-stream") || ct.starts_with("binary/") { by_ext } else { ct.starts_with("image/") };
                if !image || ct.contains("svg") || ct.contains("icon") || ct.contains("gif") {
                    return Ok(());
                }
                let f = f.clone();
                let _ = resp.GetContent(&WebResourceResponseViewGetContentCompletedHandler::create(Box::new(move |res, stream| {
                    let (Ok(()), Some(stream)) = (res, stream) else { return Ok(()) };
                    let mut buf: Vec<u8> = Vec::new();
                    let mut chunk = vec![0u8; 256 * 1024];
                    loop {
                        let mut read = 0u32;
                        let hr = stream.Read(chunk.as_mut_ptr() as *mut _, chunk.len() as u32, Some(&mut read));
                        if hr.is_err() || read == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..read as usize]);
                        if buf.len() > 25 * 1024 * 1024 {
                            return Ok(());
                        }
                    }
                    // les vraies pages de scan pèsent au moins quelques dizaines de Ko
                    if buf.len() > 30_000 {
                        f(uri, buf);
                    }
                    Ok(())
                })));
                Ok(())
            })),
            &mut token,
        );
        Some(token)
    }
}

pub fn off_image_response(wv: &Wv, token: i64) {
    unsafe {
        if let Ok(w2) = wv.cast::<ICoreWebView2_2>() {
            let _ = w2.remove_WebResourceResponseReceived(token);
        }
    }
}


// ---------------------------------------------------------------- Zoom et recherche dans la page

/// Zoom changé dans l'onglet (Ctrl+molette, Ctrl+plus/moins, Ctrl+0 ou par RustNgo).
pub fn on_zoom(ctrl: &ICoreWebView2Controller, f: impl Fn(f64) + 'static) {
    let mut token = 0i64;
    unsafe {
        let _ = ctrl.add_ZoomFactorChanged(
            &ZoomFactorChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(c) = sender {
                    let mut z = 1.0f64;
                    c.ZoomFactor(&mut z)?;
                    f(z);
                }
                Ok(())
            })),
            &mut token,
        );
    }
}

/// La vue perd le focus (clic dans une autre vue) : sert à refermer la fenêtre d'une extension.
pub fn on_lost_focus(ctrl: &ICoreWebView2Controller, f: impl Fn() + 'static) {
    let mut token = 0i64;
    unsafe {
        let _ = ctrl.add_LostFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                f();
                Ok(())
            })),
            &mut token,
        );
    }
}

fn finder(wv: &Wv) -> Option<ICoreWebView2Find> {
    unsafe { wv.cast::<ICoreWebView2_28>().ok()?.Find().ok() }
}

/// Résultats de la recherche dans la page : (n° du résultat affiché, à partir de 1 ; nombre de résultats).
pub fn on_find(wv: &Wv, f: impl Fn(i32, i32) + 'static) {
    let Some(find) = finder(wv) else { return };
    let f = std::rc::Rc::new(f);
    let report = |find: &ICoreWebView2Find, f: &dyn Fn(i32, i32)| unsafe {
        let (mut i, mut n) = (0i32, 0i32);
        let _ = find.ActiveMatchIndex(&mut i);
        let _ = find.MatchCount(&mut n);
        f(i, n);
    };
    let mut token = 0i64;
    unsafe {
        let f1 = f.clone();
        let _ = find.add_ActiveMatchIndexChanged(
            &FindActiveMatchIndexChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(s) = sender {
                    report(&s, &*f1);
                }
                Ok(())
            })),
            &mut token,
        );
        let f2 = f.clone();
        let _ = find.add_MatchCountChanged(
            &FindMatchCountChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(s) = sender {
                    report(&s, &*f2);
                }
                Ok(())
            })),
            &mut token,
        );
    }
}

/// Lance une recherche (sans la fenêtre de recherche de WebView2 : RustNgo a la sienne).
/// Faux si le moteur WebView2 installé est trop ancien pour cette fonction.
pub fn find_start(wv: &Wv, env: &ICoreWebView2Environment, term: &str, case: bool) -> bool {
    let Some(find) = finder(wv) else { return false };
    unsafe {
        let Ok(env15) = env.cast::<ICoreWebView2Environment15>() else { return false };
        let Ok(opts) = env15.CreateFindOptions() else { return false };
        let _ = opts.SetFindTerm(&h(term));
        let _ = opts.SetIsCaseSensitive(case);
        let _ = opts.SetShouldHighlightAllMatches(true);
        let _ = opts.SetSuppressDefaultFindDialog(true);
        find.Start(&opts, &FindStartCompletedHandler::create(Box::new(|_| Ok(())))).is_ok()
    }
}

pub fn find_next(wv: &Wv, forward: bool) {
    if let Some(find) = finder(wv) {
        unsafe {
            let _ = if forward { find.FindNext() } else { find.FindPrevious() };
        }
    }
}

pub fn find_stop(wv: &Wv) {
    if let Some(find) = finder(wv) {
        unsafe {
            let _ = find.Stop();
        }
    }
}


/// Mode sombre de Chromium pour cet onglet (« Auto Dark Mode ») : il assombrit les fonds clairs et
/// éclaircit le texte sans toucher aux photos, contrairement à une inversion des couleurs de la page.
/// Le réglage reste valable pour les pages suivantes de l'onglet, jusqu'au prochain appel.
pub fn set_auto_dark(wv: &Wv, on: bool) {
    let params = if on { r#"{"enabled":true}"# } else { r#"{"enabled":false}"# };
    cdp(wv, "Emulation.setAutoDarkModeOverride", params, |_| {});
}

/// Appel au protocole DevTools de la page (capture d'écran…) ; `cb` reçoit la réponse JSON.
pub fn cdp(wv: &Wv, method: &str, params: &str, cb: impl FnOnce(Option<String>) + 'static) {
    unsafe {
        let _ = wv.CallDevToolsProtocolMethod(
            &h(method),
            &h(params),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |res, json| {
                cb(res.ok().map(|_| json));
                Ok(())
            })),
        );
    }
}

// ------------------------------------------------------------------ extensions de Chrome et d'Edge

/// Profil qui porte les extensions (celui des onglets normaux).
fn ext_profile(wv: &Wv) -> Option<ICoreWebView2Profile7> {
    profile(wv)?.cast::<ICoreWebView2Profile7>().ok()
}

fn ext_info(e: &ICoreWebView2BrowserExtension) -> (String, String, bool) {
    unsafe {
        let (mut id, mut name) = (PWSTR::null(), PWSTR::null());
        let _ = e.Id(&mut id);
        let _ = e.Name(&mut name);
        let mut on = BOOL::default();
        let _ = e.IsEnabled(&mut on);
        (take_pwstr(id), take_pwstr(name), on.as_bool())
    }
}

/// Installe une extension décompressée : `done` reçoit (identifiant, nom) ou la raison du refus.
pub fn ext_add(wv: &Wv, dir: &std::path::Path, done: impl FnOnce(std::result::Result<(String, String), String>) + 'static) {
    let Some(p) = ext_profile(wv) else {
        done(Err(rustngo::i18n::tr("WebView2 trop ancien pour les extensions (mettre à jour Microsoft Edge WebView2)")));
        return;
    };
    let done = std::rc::Rc::new(std::cell::RefCell::new(Some(Box::new(done) as Box<dyn FnOnce(std::result::Result<(String, String), String>)>)));
    let d2 = done.clone();
    let r = unsafe {
        p.AddBrowserExtension(
            &HSTRING::from(dir.as_os_str()),
            &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |res, ext| {
                let out: std::result::Result<(String, String), String> = match (res, ext) {
                    (Ok(()), Some(e)) => {
                        let (id, name, _) = ext_info(&e);
                        Ok((id, name))
                    }
                    (Err(e), _) => Err(ext_error(&e)),
                    (Ok(()), None) => Err(rustngo::i18n::tr("extension refusée")),
                };
                if let Some(f) = d2.borrow_mut().take() {
                    f(out);
                }
                Ok(())
            })),
        )
    };
    if let Err(e) = r {
        if let Some(f) = done.borrow_mut().take() {
            f(Err(ext_error(&e)));
        }
    }
}

fn ext_error(e: &windows::core::Error) -> String {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NOT_SUPPORTED, E_ACCESSDENIED};
    let c = e.code();
    use rustngo::i18n::{tr, trf};
    if c == ERROR_NOT_SUPPORTED.to_hresult() {
        tr("extensions désactivées dans WebView2 (redémarrer RustNgo)")
    } else if c == ERROR_FILE_NOT_FOUND.to_hresult() {
        tr("manifest.json introuvable ou invalide")
    } else if c == E_ACCESSDENIED {
        tr("un fichier de l'extension porte un nom réservé (commençant par « _ »)")
    } else {
        trf("WebView2 refuse l'extension ({})", &[&e.message()])
    }
}

/// Extensions installées dans le profil : (identifiant, nom, active).
pub fn ext_list(wv: &Wv, done: impl FnOnce(Vec<(String, String, bool)>) + 'static) {
    let Some(p) = ext_profile(wv) else {
        done(Vec::new());
        return;
    };
    let _ = unsafe {
        p.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |res, list| {
            let mut out = Vec::new();
            if let (Ok(()), Some(l)) = (res, list) {
                let mut n = 0u32;
                let _ = l.Count(&mut n);
                for i in 0..n {
                    if let Ok(e) = l.GetValueAtIndex(i) {
                        out.push(ext_info(&e));
                    }
                }
            }
            done(out);
            Ok(())
        })))
    };
}

/// Agit sur une extension installée : l'activer, la désactiver ou la retirer.
pub fn ext_act(wv: &Wv, id: &str, act: ExtAct) {
    let Some(p) = ext_profile(wv) else { return };
    let id = id.to_string();
    let _ = unsafe {
        p.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |res, list| {
            if let (Ok(()), Some(l)) = (res, list) {
                let mut n = 0u32;
                let _ = l.Count(&mut n);
                for i in 0..n {
                    let Ok(e) = l.GetValueAtIndex(i) else { continue };
                    if ext_info(&e).0 != id {
                        continue;
                    }
                    match act {
                        ExtAct::Enable(on) => {
                            let _ = e.Enable(on, &BrowserExtensionEnableCompletedHandler::create(Box::new(|_| Ok(()))));
                        }
                        ExtAct::Remove => {
                            let _ = e.Remove(&BrowserExtensionRemoveCompletedHandler::create(Box::new(|_| Ok(()))));
                        }
                    }
                }
            }
            Ok(())
        })))
    };
}

#[derive(Debug, Clone, Copy)]
pub enum ExtAct {
    Enable(bool),
    Remove,
}
