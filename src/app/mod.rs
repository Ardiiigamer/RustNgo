//! RustNgo : fenêtre, onglets, panneaux et branchement du bloqueur.

mod claude;
mod features;
mod proxy;
mod default_browser;
mod local;
mod ocr;
mod sys;
mod systools;
mod wv2;

use adblock::Engine;
use rustngo::filters::{self, Decision};
use rustngo::store::*;
use rustngo::util::*;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Icon, Window, WindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

const TOOLBAR_HTML: &str = include_str!("../../ui/toolbar.html");
const PANEL_HTML: &str = include_str!("../../ui/panel.html");
const SUGGEST_HTML: &str = include_str!("../../ui/suggest.html");
const NEWTAB_HTML: &str = include_str!("../../ui/newtab.html");
const VOLS_HTML: &str = include_str!("../../ui/vols.html");
const NOUVEAUTES_HTML: &str = include_str!("../../ui/nouveautes.html");
const AIRPORTS_JSON: &str = include_str!("../../assets/airports.json");
use rustngo::security::SECURITY_JS;
const ICON_RGBA: &[u8] = include_bytes!("../../assets/icon64.rgba");

const TAB_H: f64 = 36.0;
const BAR_H: f64 = 42.0;
const INFO_H: f64 = 44.0;
const PANEL_W: f64 = 400.0;
const UI_THROTTLE: Duration = Duration::from_millis(120);

// ------------------------------------------------------------------ Événements

pub enum DlMsg {
    Start { url: String, path: String, total: u64, private: bool, tab: u32 },
    Progress { received: u64, total: u64 },
    State { state: i32, path: String, why: i32, resumable: bool },
}

pub enum Ev {
    Toolbar(String),
    Panel(String),
    Title(u32, String),
    Load(u32, bool, String),
    Source(u32, String),
    NewTab(String),
    Action(String),
    Favicon(u32, String),
    Audio(u32, bool),
    FullScreen(u32, bool),
    /// le filtre réseau a coupé une connexion
    FilterWake,
    /// adresses transmises par un autre lancement (lien cliqué dans une autre appli)
    OpenUrls(Vec<String>),
    /// rapport du contrôle de sécurité (onglet, adresse, JSON)
    Security(u32, String, Option<String>),
    Blocked,
    Dl(u64, DlMsg),
    Engine(Box<Engine>, Vec<String>, String),
    ListsStatus(String),
    ClearDone(String),
    Claude(claude::ClaudeReq, std::sync::mpsc::Sender<String>),
    ClaudeLabels(u32, Vec<(u64, String)>),
    System(String, Value),
    Imported(Box<rustngo::import::Imported>, String),
    /// message de la page « Vols » (onglet, adresse de la page, JSON)
    Vols(u32, String, String),
    /// réponse prête pour la page « Vols » (onglet, JSON)
    VolsReply(u32, String),
    /// clé Travelpayouts vérifiée (onglet, n° de requête, clé, identifiant partenaire, résultat)
    VolsToken(u32, u64, String, String, Result<(), String>),
    /// alertes de prix vérifiées (page qui l'a demandé, résultats bruts par alerte)
    VolsChecked(Option<(u32, u64)>, Vec<(String, Option<String>)>),
    /// lecteur vidéo en iframe repéré : lui injecter ses propres règles (onglet, adresse du lecteur)
    FrameRules(u32, String),
    /// traduction d'une image de scan prête (onglet, JSON)
    ScanDone(u32, String),
}

// ------------------------------------------------------------------ État partagé avec les rappels COM

#[derive(Default)]
pub struct Shared {
    engine: RefCell<Option<Arc<Engine>>>,
    popups: RefCell<HashSet<String>>,
    adblock: Cell<bool>,
    youtube: Cell<bool>,
    allow: RefCell<Vec<String>>,
    blocked_total: Cell<u64>,
    popups_blocked: Cell<u64>,
    dl_ops: RefCell<HashMap<u64, wv2::DlOp>>,
    dl_next: Cell<u64>,
}

impl Shared {
    /// Le bloqueur s'applique-t-il à cette page ?
    fn active_for(&self, url: &str) -> bool {
        if !self.adblock.get() {
            return false;
        }
        let host = host_of(url);
        !host.is_empty() && !self.allow.borrow().iter().any(|p| host_matches(&host, p))
    }

    fn is_ad_popup(&self, url: &str, opener: &str) -> bool {
        if !self.active_for(opener) {
            return false;
        }
        let host = host_of(url);
        if host.is_empty() {
            return false;
        }
        if filters::is_popup_domain(&self.popups.borrow(), &host) {
            return true;
        }
        if filters::looks_like_ad_link(url) && host_of(opener) != host {
            return true;
        }
        match self.engine.borrow().as_ref() {
            Some(e) => filters::should_block(e, url, opener, "subdocument"),
            None => false,
        }
    }
}

#[derive(Default)]
struct TabShared {
    top: RefCell<String>,
    blocked: Cell<u32>,
    seen: Cell<u32>,
    script_id: RefCell<Option<String>>,
    /// Domaines tiers contactés par la page : (requêtes, bloquées)
    domains: RefCell<HashMap<String, (u32, u32)>>,
    /// En-têtes HTTP du document affiché (contrôle de sécurité)
    doc_headers: RefCell<Vec<(String, String)>>,
    /// Pages ouvertes dans des iframes (lecteurs vidéo…) : site → adresse
    frames: RefCell<HashMap<String, String>>,
    /// Lecteurs vidéo de la page (iframes d'autres sites) et ce qui y a été bloqué
    players: RefCell<Vec<rustngo::players::Seen>>,
    /// Règles propres aux lecteurs injectées pour la page en cours (identifiants des scripts)
    frame_scripts: RefCell<Vec<String>>,
    /// Traduction des scans active dans cet onglet (elle suit l'onglet d'un chapitre à l'autre)
    scans_on: Cell<bool>,
    /// écoute des images reçues (seulement pendant la traduction des scans : rien ne ralentit les autres pages)
    img_token: Cell<Option<i64>>,
}

struct Tab {
    id: u32,
    private: bool,
    title: String,
    url: String,
    favicon: String,
    loading: bool,
    audio: bool,
    muted: bool,
    wv: Option<WebView>,
    ts: Rc<TabShared>,
    last_active: Instant,
    suspended: bool,
    /// Adresse à charger une fois l'onglet prêt (après un premier passage par about:blank)
    pending_url: Option<String>,
    heal_tried: bool,
    /// Contrôle de sécurité de la page affichée
    security: Vec<rustngo::security::Finding>,
    sec_url: String,
    sec_dismissed: bool,
}

impl Tab {
    fn new(id: u32, url: &str, title: &str, private: bool) -> Self {
        Self {
            id,
            private,
            title: title.to_string(),
            url: url.to_string(),
            favicon: String::new(),
            loading: false,
            audio: false,
            muted: false,
            wv: None,
            ts: Rc::new(TabShared::default()),
            last_active: Instant::now(),
            suspended: false,
            pending_url: None,
            heal_tried: false,
            security: Vec::new(),
            sec_url: String::new(),
            sec_dismissed: false,
        }
    }
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(w.max(1.0), h.max(1.0)).into(),
    }
}

fn key_action(k: &wv2::Keys) -> Option<String> {
    let a = match (k.ctrl, k.shift, k.alt, k.vk) {
        (true, false, false, 0x54) | (true, false, false, 0x4E) => "newTab",
        (true, true, false, 0x54) => "reopenTab",
        (true, true, false, 0x4E) => "togglePrivate",
        (true, true, false, 0x41) => "tabSearch",
        (true, false, false, 0x57) | (true, false, false, 0x73) => "closeTab",
        (true, _, false, 0x4C) | (false, false, false, 0x75) | (false, false, true, 0x44) => "focusAddress",
        (true, false, false, 0x48) => "history",
        (true, false, false, 0x44) => "star",
        (true, true, false, 0x4F) => "bookmarks",
        (true, false, false, 0x4A) => "downloads",
        (true, false, false, 0x09) | (true, false, false, 0x22) => "nextTab",
        (true, true, false, 0x09) | (true, false, false, 0x21) => "prevTab",
        (true, true, false, 0x21) => "moveTabLeft",
        (true, true, false, 0x22) => "moveTabRight",
        (true, false, false, v @ 0x31..=0x39) => return Some(format!("tab{}", v - 0x30)),
        (false, false, false, 0x7A) => "fullscreen",
        _ => return None,
    };
    Some(a.to_string())
}

/// Sert l'interface (barre et panneaux) via le protocole interne `rustngo://` (http://rustngo.localhost).
fn serve_ui(_id: wry::WebViewId, req: wry::http::Request<Vec<u8>>) -> wry::http::Response<std::borrow::Cow<'static, [u8]>> {
    let body: Option<&'static str> = match req.uri().path() {
        "/toolbar.html" => Some(TOOLBAR_HTML),
        "/panel.html" => Some(PANEL_HTML),
        "/suggest.html" => Some(SUGGEST_HTML),
        _ => None,
    };
    let builder = wry::http::Response::builder()
        .header("Content-Type", "text/html; charset=utf-8")
        .header("Cache-Control", "no-store");
    match body {
        Some(b) => builder.status(200).body(std::borrow::Cow::Borrowed(b.as_bytes())),
        None => builder.status(404).body(std::borrow::Cow::Borrowed(&b""[..])),
    }
    .unwrap_or_else(|_| wry::http::Response::new(std::borrow::Cow::Borrowed(&b""[..])))
}

/// Les messages ne sont acceptés que s'ils viennent de l'interface de RustNgo.
fn ui_origin_ok(uri: &wry::http::Uri) -> bool {
    uri.host() == Some("rustngo.localhost") || uri.to_string().starts_with("rustngo://")
}

/// Journal d'erreurs (%LOCALAPPDATA%\RustNgo\debug.log), limité en taille.
pub fn debug_log(paths: &Paths, line: &str) {
    use std::io::Write;
    let path = paths.data.join("debug.log");
    if std::fs::metadata(&path).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{}] {line}", now_ms());
    }
}

const NEWTAB: &str = "rustngo:newtab";
/// Outil « Vols pas chers » (page intégrée)
const VOLS: &str = "rustngo:vols";
/// Page des nouveautés (historique des versions)
const NOUVEAUTES: &str = "rustngo:nouveautes";

/// Pages intégrées à RustNgo (chargées en HTML, sans adresse web)
fn is_internal(url: &str) -> bool {
    url == NEWTAB || url == VOLS || url == NOUVEAUTES
}

const SCANS_JS: &str = include_str!("../../assets/scans.js");
const PERF_JS: &str = include_str!("../../assets/perf.js");
const TR_JS: &str = include_str!("../../assets/translate.js");
const SCANS_FONTS: &str = include_str!("../../assets/scans-fonts.css");

/// Script de traduction des scans pour la page (polices et jeton de session compris).
/// Textes reçus d'une page : au plus 400, chacun limité.
fn clean_texts(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().take(400).map(|x| x.as_str().unwrap_or("").chars().take(3000).collect()).collect()).unwrap_or_default()
}

/// Script de traduction des sous-titres (tous les cadres de la page).
fn tr_script(nonce: &str, subs: bool) -> String {
    TR_JS.replace("__TRNONCE__", nonce).replace("__TRCFG__", &json!({"subs": subs}).to_string())
}

fn scans_script(nonce: &str) -> String {
    SCANS_JS.replace("__NONCE__", nonce).replace("\"__FONTS__\"", &serde_json::to_string(SCANS_FONTS).unwrap_or_else(|_| "\"\"".into()))
}

fn vols_html(nonce: &str) -> String {
    VOLS_HTML.replace("__NONCE__", nonce).replace("__AIRPORTS__", &AIRPORTS_JSON.replace("</", "<\\/"))
}

fn display_url(url: &str) -> String {
    if url == "about:blank" || is_internal(url) || url.starts_with("data:") {
        String::new()
    } else {
        url.to_string()
    }
}

// ------------------------------------------------------------------ Application

struct App {
    window: Window,
    proxy: EventLoopProxy<Ev>,
    paths: Paths,
    settings: Settings,
    history: History,
    /// reprise de lecture des scans (dernier chapitre et position, par série)
    reading: rustngo::store::Reading,
    downloads: Downloads,
    shared: Rc<Shared>,
    toolbar: WebView,
    panel: Option<WebView>,
    /// onglet d'où vient chaque téléchargement : un onglet qui télécharge n'est jamais mis en veille
    dl_owner: HashMap<u64, u32>,
    /// dernière mesure de chaque téléchargement (moment, octets reçus) pour la vitesse
    dl_rate: HashMap<u64, (Instant, u64)>,
    dl_refresh: Instant,
    /// onglets fermés pendant un téléchargement : gardés cachés jusqu'à la fin
    parked: Vec<(u32, WebView)>,
    /// processus WebView2 principaux en service (notés pour le prochain démarrage)
    wv_pids: Vec<u32>,
    /// onglets ouverts pour relancer un téléchargement : ils se ferment dès que le fichier arrive
    dl_retry: std::collections::HashSet<u32>,
    awake: bool,
    /// « Téléchargement terminé : … » (texte, identifiant)
    dl_notice: Option<(String, u64)>,
    /// fermeture demandée pendant des téléchargements : confirmation dans la barre
    quit_notice: Option<String>,
    quit_requested: bool,
    /// liste des suggestions sous la barre d'adresse (créée à la première frappe)
    suggest: Option<WebView>,
    sugg: Vec<rustngo::store::Sugg>,
    sugg_q: String,
    /// position de la barre d'adresse dans la fenêtre (gauche, largeur, bas)
    sugg_at: (f64, f64, f64),
    panel_kind: String,
    env: ICoreWebView2Environment,
    tabs: Vec<Tab>,
    active: usize,
    next_id: u32,
    closed: Vec<SessionTab>,
    ui_dirty: bool,
    panel_dirty: bool,
    last_ui: Instant,
    lists_status: String,
    hist_query: String,
    hist_message: String,
    last_maint: Instant,
    last_save: Instant,
    last_autoclean: Instant,
    session_dirty: bool,
    filters_busy: bool,
    sys: features::SysState,
    claude: features::ClaudeState,
    diag_pages: u32,
    reload_on_engine: bool,
    own_env: bool,
    browser_args: String,
    bookmarks: Bookmarks,
    import_msg: String,
    import_busy: bool,
    /// plein écran demandé par la page (vidéo) / par F11
    fs_page: bool,
    fs_user: bool,
    /// filtre réseau local (PAC + mandataire 127.0.0.1)
    filt: Arc<proxy::ProxyState>,
    filt_seen: u64,
    filt_port: Option<u16>,
    filt_full: bool,
    filt_checked: bool,
    /// vols : clé, alertes, jeton de la page, vérification en cours, message de baisse de prix
    vols: rustngo::flights::Store,
    vols_nonce: String,
    vols_checking: bool,
    vols_notice: Option<String>,
    /// avis « RustNgo est passé à la version… » (une fois, après une mise à jour)
    maj_notice: Option<String>,
    /// nouvelle version prête sur le disque pendant que cette fenêtre reste ouverte : « Redémarrer »
    restart_notice: Option<String>,
    restart_requested: bool,
    restart_dismissed: Option<String>,
    update_checked: Instant,
    /// travail demandé par chaque onglet sur la dernière minute (début, caractères, images) : une page
    /// ne peut pas faire tourner la traduction en continu à son profit
    work_budget: HashMap<u32, (Instant, usize, usize)>,
    /// dernière demande d'installation de la lecture d'une langue à Windows
    last_install: Option<Instant>,
    vols_after: Instant,
    /// traduction des scans : fil de travail, mémoire des séries, jeton de session, script de page
    scans_tx: Option<ocr::Workers>,
    /// jeton du script de traduction des sous-titres (tous les cadres)
    tr_nonce: String,
    /// service de traduction choisi (Google puis local, local seul, Google seul)
    tr_mode: Arc<std::sync::atomic::AtomicU8>,
    scans_mem: Arc<std::sync::Mutex<rustngo::scans::Memory>>,
    scans_images: Arc<std::sync::Mutex<ocr::ImageCache>>,
    /// décodage vidéo par la carte graphique : 1 = AV1, 2 = VP9, 4 = connu
    hw_video: Arc<std::sync::atomic::AtomicU8>,
    scans_nonce: String,
    scans_js: Rc<String>,
    _ctx: WebContext,
}

pub fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|a| a == "--elevated").unwrap_or(false) {
        std::process::exit(features::elevated_task(&args[2..]));
    }
    if sys::apply_pending_update() {
        return;
    }
    let targets = default_browser::cli_targets();
    if !sys::single_instance() {
        // RustNgo est déjà ouvert : il ouvrira le lien dans un nouvel onglet
        default_browser::send_to_running(&targets);
        return;
    }
    let paths = Paths {
        config: sys::env_dir("APPDATA", ".").join("RustNgo"),
        data: sys::env_dir("LOCALAPPDATA", ".").join("RustNgo"),
    };
    let _ = std::fs::create_dir_all(&paths.config);
    let _ = std::fs::create_dir_all(&paths.data);
    // les processus WebView2 de la fenêtre précédente doivent être partis avant d'en créer
    sys::wait_previous_webviews(&paths.data);
    // erreur interne : notée dans le journal avec son endroit, pour être corrigée
    {
        let log = paths.clone();
        std::panic::set_hook(Box::new(move |info| {
            let at = info.location().map(|l| format!(" ({}:{})", l.file(), l.line())).unwrap_or_default();
            let what = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
            let fil = std::thread::current().name().unwrap_or("principal").to_string();
            debug_log(&log, &format!("ERREUR INTERNE dans « {fil} »{at} : {what}"));
        }));
    }
    let settings: Settings = load_json(&paths.settings());
    let settings_translator = settings.translator.clone();

    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = match WindowBuilder::new()
        .with_title("RustNgo")
        .with_inner_size(tao::dpi::LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(520.0, 360.0))
        .with_window_icon(Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64).ok())
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => {
            sys::error_box("RustNgo", &format!("Impossible de créer la fenêtre : {e}"));
            return;
        }
    };

    // décodage vidéo par la carte graphique : dernier résultat connu tout de suite, vérifié de nouveau en arrière-plan
    let hw_video = {
        let hw = Arc::new(std::sync::atomic::AtomicU8::new(std::fs::read_to_string(paths.data.join("video-materiel.txt")).ok().and_then(|t| t.trim().parse::<u8>().ok()).unwrap_or(0)));
        let (h2, file) = (hw.clone(), paths.data.join("video-materiel.txt"));
        let _ = std::thread::Builder::new().name("video".into()).spawn(move || {
            let (av1, vp9) = sys::hw_video_decode();
            let v = 4 | av1 as u8 | (vp9 as u8) << 1;
            h2.store(v, std::sync::atomic::Ordering::Relaxed);
            let _ = std::fs::write(file, v.to_string());
        });
        hw
    };
    let mut ctx = WebContext::new(Some(paths.webview()));
    let mut args = String::from("--disable-features=msWebOOUI,msPdfOOUI");
    if settings.cache_max_mb > 0 {
        args.push_str(&format!(" --disk-cache-size={}", settings.cache_max_mb as u64 * 1024 * 1024));
    }
    // Filtre réseau local : les domaines publicitaires sont coupés avant toute connexion.
    let filt = Arc::new(proxy::ProxyState::default());
    filt.enabled.store(settings.adblock_enabled, std::sync::atomic::Ordering::Relaxed);
    {
        let p = proxy.clone();
        filt.set_waker(Box::new(move || {
            let _ = p.send_event(Ev::FilterWake);
        }));
    }
    let filt_full = paths.data.join("filtre-reseau-complet.txt").exists();
    let filt_port = proxy::start(filt.clone()).ok();
    if let Some(port) = filt_port {
        if filt_full {
            args.push_str(&format!(" --proxy-server=http://127.0.0.1:{port}"));
            filt.set_pac(String::new());
        } else {
            let f = filt.clone();
            let dir = paths.filters();
            let cookies = settings.hide_cookie_banners;
            let rules = settings.user_rules.clone();
            let _ = std::thread::Builder::new().name("pac".into()).spawn(move || {
                let hosts = filters::blocked_hosts_from_dir(&dir, cookies, &rules.join("\n"));
                f.set_pac(filters::pac_script(&hosts, port));
            });
            args.push_str(&format!(" --proxy-pac-url=http://127.0.0.1:{port}/rustngo.pac"));
        }
    }
    let width = window.inner_size().to_logical::<f64>(window.scale_factor()).width;
    let p = proxy.clone();
    let browser_args = args.clone();
    let toolbar = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_additional_browser_args(args)
        .with_custom_protocol("rustngo".into(), serve_ui)
        .with_url("rustngo://localhost/toolbar.html")
        .with_bounds(rect(0.0, 0.0, width, TAB_H + BAR_H))
        .with_ipc_handler(move |req| {
            if ui_origin_ok(req.uri()) {
                let _ = p.send_event(Ev::Toolbar(req.into_body()));
            }
        })
        .with_browser_accelerator_keys(false)
        .build_as_child(&window);
    let toolbar = match toolbar {
        Ok(t) => t,
        Err(e) => {
            sys::error_box(
                "RustNgo",
                &format!(
                    "Le moteur Microsoft Edge WebView2 n'a pas pu démarrer.\n\nInstalle « WebView2 Runtime » (gratuit) depuis :\nhttps://go.microsoft.com/fwlink/p/?LinkId=2124703\n\nDétail : {e}"
                ),
            );
            return;
        }
    };
    let env = toolbar.environment();
    wv2::set_tracking_prevention(&toolbar.webview(), &settings.tracking_prevention);

    let shared = Rc::new(Shared::default());
    shared.adblock.set(settings.adblock_enabled);
    shared.youtube.set(settings.adblock_youtube);
    *shared.allow.borrow_mut() = settings.adblock_allowlist.clone();
    let builtin = Arc::new(filters::builtin_engine());
    filt.set_engine(builtin.clone());
    *shared.engine.borrow_mut() = Some(builtin);
    *shared.popups.borrow_mut() = filters::load_popups(&paths.filters());

    let history = History::load(&paths.history(), settings.history_days);
    let reading: rustngo::store::Reading = load_json(&paths.reading());
    let bookmarks = Bookmarks::load(&paths.bookmarks());
    let downloads = Downloads::load(&paths.downloads());
    shared.dl_next.set(downloads.next_id);

    let scans_mem: rustngo::scans::Memory = load_json(&paths.scans());
    let scans_nonce = sys::random_token();
    let mut vols: rustngo::flights::Store = load_json(&paths.vols());
    // clé Travelpayouts : chiffrée pour ce compte Windows sur le disque, en clair seulement en mémoire
    let plain_on_disk = !vols.token.is_empty();
    if vols.token.is_empty() && !vols.token_protected.is_empty() {
        vols.token = sys::unprotect(&vols.token_protected).unwrap_or_default();
    }
    let mut app = App {
        window,
        proxy,
        paths,
        settings,
        history,
        reading,
        downloads,
        shared,
        toolbar,
        panel: None,
        dl_owner: HashMap::new(),
        dl_rate: HashMap::new(),
        dl_refresh: Instant::now(),
        parked: Vec::new(),
        wv_pids: Vec::new(),
        dl_retry: Default::default(),
        awake: false,
        dl_notice: None,
        quit_notice: None,
        quit_requested: false,
        suggest: None,
        sugg: Vec::new(),
        sugg_q: String::new(),
        sugg_at: (0.0, 0.0, 0.0),
        panel_kind: String::new(),
        env,
        tabs: vec![],
        active: 0,
        next_id: 1,
        closed: vec![],
        ui_dirty: true,
        panel_dirty: false,
        last_ui: Instant::now() - Duration::from_secs(1),
        lists_status: "Listes de filtres : chargement…".into(),
        hist_query: String::new(),
        hist_message: String::new(),
        last_maint: Instant::now(),
        last_save: Instant::now(),
        last_autoclean: Instant::now(),
        session_dirty: false,
        filters_busy: false,
        sys: Default::default(),
        claude: Default::default(),
        diag_pages: 0,
        reload_on_engine: false,
        own_env: false,
        browser_args: browser_args.clone(),
        bookmarks,
        import_msg: String::new(),
        import_busy: false,
        fs_page: false,
        fs_user: false,
        filt,
        filt_seen: 0,
        filt_port,
        filt_full,
        filt_checked: false,
        vols,
        vols_nonce: sys::random_token(),
        vols_checking: false,
        vols_notice: None,
        maj_notice: None,
        restart_notice: None,
        restart_requested: false,
        restart_dismissed: None,
        update_checked: Instant::now(),
        work_budget: HashMap::new(),
        last_install: None,
        vols_after: Instant::now() + Duration::from_secs(90),
        scans_tx: None,
        tr_nonce: sys::random_token(),
        tr_mode: Arc::new(std::sync::atomic::AtomicU8::new(local::mode_of(&settings_translator))),
        scans_mem: Arc::new(std::sync::Mutex::new(scans_mem)),
        scans_images: Arc::new(std::sync::Mutex::new(ocr::ImageCache::default())),
        hw_video,
        scans_nonce: scans_nonce.clone(),
        scans_js: Rc::new(scans_script(&scans_nonce)),
        _ctx: ctx,
    };
    // juste après une mise à jour : un avis propose la page des nouveautés (une seule fois)
    let current = env!("CARGO_PKG_VERSION");
    if app.settings.seen_version != current {
        let updated = std::env::args().any(|a| a == "--after-update") || !app.settings.seen_version.is_empty();
        if updated {
            app.maj_notice = Some(format!("RustNgo est passé à la version {current}."));
        }
        app.settings.seen_version = current.to_string();
        let _ = save_json(&app.paths.settings(), &app.settings);
    }
    if plain_on_disk {
        app.save_vols(); // ancienne clé enregistrée en clair : chiffrée dès maintenant
    }
    app.start();

    event_loop.run(move |event, _, control_flow| {
        app.handle(event, control_flow);
    });
}

impl App {
    // -------------------------------------------------------------- Démarrage / arrêt

    fn start(&mut self) {
        self.start_filters(false);
        self.claude_sync();
        self.auto_clean_downloads();
        let session: Session = load_json(&self.paths.session());
        let urls = default_browser::cli_targets();
        default_browser::start_server(self.proxy.clone());
        if let Ok(exe) = std::env::current_exe() {
            default_browser::refresh(&exe);
        }
        if self.downloads.items.is_empty() && self.history.entries.is_empty() {
            debug_log(&self.paths, "premier lancement");
        }
        if self.settings.restore_session && !session.tabs.is_empty() {
            for t in &session.tabs {
                let id = self.alloc_id();
                self.tabs.push(Tab::new(id, &t.url, &t.title, false));
            }
            self.active = session.active.min(self.tabs.len() - 1);
        }
        for u in &urls {
            let id = self.alloc_id();
            let target = if u.starts_with("file:") { u.clone() } else { to_url(u, &self.settings.search_engine) };
            self.tabs.push(Tab::new(id, &target, "", false));
            self.active = self.tabs.len() - 1;
        }
        if self.tabs.is_empty() {
            let id = self.alloc_id();
            let home = self.settings.homepage.clone();
            self.tabs.push(Tab::new(id, &home, "", false));
            self.active = 0;
        }
        let a = self.active;
        self.show_tab(a);
        self.layout();
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn shutdown(&mut self) {
        self.record_webview_pids();
        let _ = std::fs::remove_file(self.paths.claude_token());
        self.save_session();
        self.end_private_session();
        self.history.save(&self.paths.history(), self.settings.history_days);
        self.downloads.dirty = true;
        self.downloads.save(&self.paths.downloads());
        let _ = save_json(&self.paths.settings(), &self.settings);

        let core = self.toolbar.webview();
        if self.settings.clear_cache_on_exit {
            let (tx, rx) = std::sync::mpsc::channel();
            wv2::clear_data(&core, wv2::DATA_CACHE, 0.0, now_ms() as f64 / 1000.0 + 60.0, move |ok| {
                let _ = tx.send(ok);
            });
            pump_until(&rx, Duration::from_secs(4));
        }
        if self.settings.clear_cookies_on_exit {
            if let Ok(cookies) = self.toolbar.cookies() {
                for c in cookies {
                    let domain = c.domain().unwrap_or("").trim_start_matches('.').to_ascii_lowercase();
                    let trusted = self.settings.trusted_sites.iter().any(|t| host_matches(&domain, t));
                    if !trusted {
                        let _ = self.toolbar.delete_cookie(&c);
                    }
                }
            }
        }
        for t in &mut self.tabs {
            t.wv = None;
        }
        self.parked.clear();
        if self.awake {
            sys::keep_awake(false);
            self.awake = false;
        }
        self.panel = None;
    }

    fn save_session(&mut self) {
        let mut s = Session::default();
        for (i, t) in self.tabs.iter().enumerate() {
            if t.private || !t.url.starts_with("http") {
                continue;
            }
            if i == self.active {
                s.active = s.tabs.len();
            }
            s.tabs.push(SessionTab { url: t.url.clone(), title: t.title.clone() });
        }
        let _ = save_json(&self.paths.session(), &s);
        self.session_dirty = false;
    }

    // -------------------------------------------------------------- Boucle d'événements

    fn handle(&mut self, event: Event<Ev>, cf: &mut ControlFlow) {
        match event {
            Event::NewEvents(StartCause::Init) => {}
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } | Event::WindowEvent { event: WindowEvent::ScaleFactorChanged { .. }, .. } => {
                self.hide_suggest();
                self.layout();
            }
            Event::WindowEvent { event: WindowEvent::Moved(_), .. } => self.hide_suggest(),
            Event::WindowEvent { event: WindowEvent::Focused(true), .. } => {
                // fenêtre ramenée au premier plan (par exemple par la nouvelle version lancée à côté)
                self.check_ready_update(true);
                // retour depuis Paramètres de Windows : l'état « navigateur par défaut » a pu changer
                if self.panel.is_some() && self.panel_kind == "settings" {
                    self.panel_dirty = true;
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                // téléchargements en cours : on demande d'abord (une fermeture les arrêterait)
                let n = self.downloads.items.iter().filter(|d| d.state == DlState::Progress).count();
                if n > 0 && self.quit_notice.is_none() {
                    self.quit_notice = Some(if n == 1 {
                        "Un téléchargement est en cours : fermer RustNgo l'arrêtera.".to_string()
                    } else {
                        format!("{n} téléchargements sont en cours : fermer RustNgo les arrêtera.")
                    });
                    self.layout();
                    self.ui_dirty = true;
                    let _ = self.window.set_focus();
                    return;
                }
                self.shutdown();
                *cf = ControlFlow::Exit;
                return;
            }
            Event::UserEvent(ev) => self.on_event(ev),
            _ => {}
        }
        if self.quit_requested {
            self.shutdown();
            *cf = ControlFlow::Exit;
            return;
        }
        if self.restart_requested {
            // « Redémarrer » : tout est enregistré, la nouvelle version rouvre les onglets
            debug_log(&self.paths, "mise à jour : redémarrage sur la nouvelle version");
            self.shutdown();
            sys::spawn_updated();
            *cf = ControlFlow::Exit;
            return;
        }
        if self.update_checked.elapsed() > Duration::from_secs(120) {
            self.check_ready_update(false);
        }
        self.count_filtered();

        let now = Instant::now();
        if now.duration_since(self.last_maint) >= Duration::from_secs(20) {
            self.last_maint = now;
            self.maintenance();
        }
        self.claude_timeouts();
        let mut wake = now + Duration::from_secs(20);
        if let Some(d) = self.claude.pending.front().map(|p| p.deadline) {
            wake = wake.min(d);
        }
        if self.ui_dirty || self.panel_dirty {
            if now.duration_since(self.last_ui) >= UI_THROTTLE {
                self.flush_ui();
            } else {
                wake = wake.min(self.last_ui + UI_THROTTLE);
            }
        }
        *cf = ControlFlow::WaitUntil(wake);
    }

    /// Connexions coupées par le filtre réseau : comptées pour l'onglet actif.
    fn count_filtered(&mut self) {
        let total = self.filt.blocked.load(std::sync::atomic::Ordering::Relaxed);
        if total > self.filt_seen {
            let d = total - self.filt_seen;
            self.filt_seen = total;
            if let Some(t) = self.tabs.get(self.active) {
                t.ts.blocked.set(t.ts.blocked.get() + d as u32);
            }
            self.shared.blocked_total.set(self.shared.blocked_total.get() + d);
            self.ui_dirty = true;
            if self.panel_kind == "shield" {
                self.panel_dirty = true;
            }
        }
        self.filt.woke();
    }

    /// Règle le filtre réseau sur l'onglet actif (bloqueur coupé pour ce site ?).
    fn sync_filter(&self) {
        use std::sync::atomic::Ordering::Relaxed;
        self.filt.enabled.store(self.settings.adblock_enabled, Relaxed);
        let url = self.tabs.get(self.active).map(|t| t.url.as_str()).unwrap_or("");
        let allowed = url.starts_with("http") && !self.shared.active_for(url) && self.settings.adblock_enabled;
        self.filt.allow_all.store(allowed, Relaxed);
        if url.starts_with("http") {
            self.filt.add_first_party(url);
        }
    }

    fn flush_ui(&mut self) {
        self.last_ui = Instant::now();
        self.sync_filter();
        if self.ui_dirty {
            self.ui_dirty = false;
            self.push_ui();
        }
        if self.panel_dirty {
            self.panel_dirty = false;
            self.push_panel();
        }
    }

    fn idx_of(&self, id: u32) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    fn on_event(&mut self, ev: Ev) {
        match ev {
            Ev::Toolbar(msg) => self.on_toolbar(&msg),
            Ev::Panel(msg) => self.on_panel(&msg),
            Ev::Title(id, title) => {
                if let Some(i) = self.idx_of(id) {
                    let t = &mut self.tabs[i];
                    t.title = title.clone();
                    if !t.private {
                        let url = t.url.clone();
                        self.history.set_title(&url, &title);
                        self.session_dirty = true;
                    }
                    if i == self.active {
                        self.window.set_title(&format!("{} — RustNgo", if title.is_empty() { "Nouvel onglet" } else { &title }));
                    }
                    self.ui_dirty = true;
                }
            }
            Ev::Load(id, started, url) => {
                if !started && url.starts_with("about:blank") {
                    if let Some(i) = self.idx_of(id) {
                        if let Some(real) = self.tabs[i].pending_url.take() {
                            self.tabs[i].url = real.clone();
                            if real == NEWTAB {
                                let html = self.newtab_html();
                                if let Some(wv) = &self.tabs[i].wv {
                                    let _ = wv.load_html(&html);
                                }
                            } else if real == VOLS {
                                if let Some(wv) = &self.tabs[i].wv {
                                    let _ = wv.load_html(&vols_html(&self.vols_nonce));
                                }
                            } else if real == NOUVEAUTES {
                                if let Some(wv) = &self.tabs[i].wv {
                                    let _ = wv.load_html(&NOUVEAUTES_HTML.replace("__VERSION__", env!("CARGO_PKG_VERSION")));
                                }
                            } else if let Some(wv) = &self.tabs[i].wv {
                                let _ = wv.load_url(&real);
                            }
                            return;
                        }
                        let t = &mut self.tabs[i];
                        t.loading = false;
                        if t.url == NEWTAB || t.url.starts_with("about:") || t.url.starts_with("data:") {
                            t.title = "Nouvel onglet".into();
                        }
                        self.ui_dirty = true;
                    }
                    return;
                }
                if !started && url.starts_with("http") && !self.filt_checked && !self.filt_full && self.filt_port.is_some() {
                    use std::sync::atomic::Ordering::Relaxed;
                    if self.filt.pac_served.load(Relaxed) > 0 {
                        self.filt_checked = true;
                        debug_log(&self.paths, "filtre réseau actif (script PAC chargé par le moteur)");
                    } else if self.diag_pages >= 3 {
                        // Le moteur ignore le script PAC : au prochain démarrage, tout passe par le filtre local.
                        self.filt_checked = true;
                        let _ = std::fs::write(self.paths.data.join("filtre-reseau-complet.txt"), "1");
                        debug_log(&self.paths, "script PAC jamais demandé : filtre réseau complet au prochain démarrage");
                    }
                }
                if !started && self.diag_pages < 40 {
                    if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
                        self.diag_pages += 1;
                        debug_log(
                            &self.paths,
                            &format!(
                                "page {} : {} requêtes vues, {} bloquées (total appels {}, réponses {}), moteur {} | filtre réseau : PAC {}×, {} connexions, {} coupées",
                                if t.private { "(onglet privé)".to_string() } else { host_of(&url) },
                                t.ts.seen.get(),
                                t.ts.blocked.get(),
                                wv2::RAW_REQUESTS.load(std::sync::atomic::Ordering::Relaxed),
                                wv2::RAW_RESPONSES.load(std::sync::atomic::Ordering::Relaxed),
                                if self.shared.engine.borrow().is_some() { "chargé" } else { "absent" },
                                self.filt.pac_served.load(std::sync::atomic::Ordering::Relaxed),
                                self.filt.connections.load(std::sync::atomic::Ordering::Relaxed),
                                self.filt.blocked.load(std::sync::atomic::Ordering::Relaxed),
                            ),
                        );
                    }
                }
                if let Some(i) = self.idx_of(id) {
                    let t = &mut self.tabs[i];
                    t.loading = started;
                    if !url.is_empty() && !(is_internal(&t.url) && (url.starts_with("about:") || url.starts_with("data:"))) {
                        t.url = url;
                    }
                    if started {
                        t.favicon.clear();
                        if t.sec_url != t.url {
                            t.security.clear();
                            t.sec_dismissed = false;
                        }
                    } else if self.settings.security_checks && t.url.starts_with("http") {
                        // Contrôle de sécurité passif : lit seulement ce que la page affiche déjà.
                        if let Some(wv) = &t.wv {
                            let p = self.proxy.clone();
                            let u = t.url.clone();
                            wv2::exec(&wv.webview(), SECURITY_JS, move |res| {
                                let _ = p.send_event(Ev::Security(id, u, res));
                            });
                        }
                    }
                    self.ui_dirty = true;
                    if self.panel_kind == "shield" && i == self.active {
                        self.panel_dirty = true;
                    }
                }
            }
            Ev::Source(id, url) => {
                if let Some(i) = self.idx_of(id) {
                    let t = &mut self.tabs[i];
                    if (url.starts_with("about:blank") || url.starts_with("data:")) && (is_internal(&t.url) || t.pending_url.is_some()) {
                        return;
                    }
                    t.url = url.clone();
                    if !t.private && url.starts_with("http") {
                        let title = t.title.clone();
                        self.history.add(&url, &title, now_ms());
                        self.session_dirty = true;
                    }
                    self.ui_dirty = true;
                }
            }
            Ev::NewTab(url) => {
                let private = self.tabs.get(self.active).map(|t| t.private).unwrap_or(false);
                self.open_tab(&url, private, true, true);
            }
            Ev::Action(a) => self.action(&a),
            Ev::Favicon(id, uri) => {
                if let Some(i) = self.idx_of(id) {
                    self.tabs[i].favicon = uri;
                    self.ui_dirty = true;
                }
            }
            Ev::FilterWake => {}
            Ev::OpenUrls(urls) => {
                let n = urls.len();
                for (i, u) in urls.iter().enumerate() {
                    let target = if u.starts_with("file:") { u.clone() } else { to_url(u, &self.settings.search_engine) };
                    self.open_tab(&target, false, i + 1 == n, false);
                }
                if self.window.is_minimized() {
                    self.window.set_minimized(false);
                }
                self.window.set_focus();
            }
            Ev::FrameRules(id, url) => {
                // Règles des listes propres au site du lecteur (correctifs uBlock, éléments à masquer),
                // exécutées seulement dans les cadres de ce site.
                let js = self.shared.engine.borrow().as_ref().and_then(|e| filters::frame_script(e, &url));
                if let (Some(js), Some(i)) = (js, self.idx_of(id)) {
                    let t = &self.tabs[i];
                    if let Some(wv) = &t.wv {
                        let ts = t.ts.clone();
                        wv2::add_doc_script(&wv.webview(), &js, move |sid| {
                            if let Some(sid) = sid {
                                ts.frame_scripts.borrow_mut().push(sid);
                            }
                        });
                    }
                }
            }
            Ev::Vols(id, source, msg) => self.on_vols(id, &source, &msg),
            Ev::ScanDone(id, json) => self.scans_post(id, &json),
            Ev::VolsReply(id, json) => self.vols_post(id, &json),
            Ev::VolsToken(id, rid, token, marker, res) => {
                let warn = match &res {
                    Ok(()) => None,
                    Err(e) if e.starts_with("refus") => {
                        let msg = "Travelpayouts refuse cette clé. Recopiez-la depuis votre profil (onglet « API token »).";
                        self.vols_post(id, &json!({"id": rid, "ok": false, "error": msg}).to_string());
                        return;
                    }
                    Err(_) => Some("Clé enregistrée, mais pas encore vérifiée : la connexion à Travelpayouts a échoué."),
                };
                self.vols.token = token;
                self.vols.marker = marker;
                self.save_vols();
                self.vols_post(id, &json!({"id": rid, "ok": true, "warning": warn, "config": self.vols.public()}).to_string());
            }
            Ev::VolsChecked(reply, results) => {
                self.vols_checking = false;
                let now = now_ms();
                let msgs = rustngo::flights::apply_results(&mut self.vols.alerts, &results, now);
                self.vols.checked = now;
                self.save_vols();
                if let Some(n) = rustngo::flights::notice(&msgs) {
                    // la page Vols ouverte au premier plan montre déjà la baisse
                    let on_page = reply.is_some() && self.tabs.get(self.active).map(|t| t.url == VOLS).unwrap_or(false);
                    if !on_page {
                        self.vols_notice = Some(n);
                        self.layout();
                        self.ui_dirty = true;
                    }
                }
                let ev = json!({"event": "alerts", "config": self.vols.public(), "messages": msgs}).to_string();
                let ids: Vec<u32> = self.tabs.iter().filter(|t| t.url == VOLS).map(|t| t.id).collect();
                for id in ids {
                    self.vols_post(id, &ev);
                }
                if let Some((id, rid)) = reply {
                    self.vols_post(id, &json!({"id": rid, "ok": true, "config": self.vols.public(), "messages": msgs}).to_string());
                }
            }
            Ev::Security(id, url, res) => {
                let Some(i) = self.idx_of(id) else { return };
                // ExecuteScript renvoie la chaîne JSON… encodée en JSON
                let report: serde_json::Value = res
                    .and_then(|r| serde_json::from_str::<String>(&r).ok())
                    .and_then(|r| serde_json::from_str(&r).ok())
                    .unwrap_or(serde_json::Value::Null);
                if report.is_null() {
                    return;
                }
                let headers = self.tabs[i].ts.doc_headers.borrow().clone();
                let findings = rustngo::security::assess(&url, &report, &headers);
                let high = findings.iter().any(|f| f.level >= 3);
                if high {
                    debug_log(&self.paths, &format!("sécurité : alerte sur {} ({})", host_of(&url), findings.iter().filter(|f| f.level >= 3).map(|f| f.title.as_str()).collect::<Vec<_>>().join(" ; ")));
                }
                let before = self.info_visible();
                let t = &mut self.tabs[i];
                if t.sec_url != url {
                    t.sec_dismissed = false;
                }
                t.sec_url = url;
                t.security = findings;
                if self.info_visible() != before {
                    self.layout();
                }
                self.ui_dirty = true;
                if self.panel_kind == "shield" && i == self.active {
                    self.panel_dirty = true;
                }
            }
            Ev::FullScreen(id, on) => {
                let is_active = self.tabs.get(self.active).map(|t| t.id == id).unwrap_or(false);
                if is_active || !on {
                    self.fs_page = on && is_active;
                    self.apply_fullscreen();
                }
            }
            Ev::Audio(id, playing) => {
                if let Some(i) = self.idx_of(id) {
                    self.tabs[i].audio = playing;
                    self.ui_dirty = true;
                }
            }
            Ev::Blocked => {
                self.ui_dirty = true;
                if self.panel_kind == "shield" {
                    self.panel_dirty = true;
                }
            }
            Ev::Dl(id, msg) => self.on_download(id, msg),
            Ev::Engine(engine, popups, status) => {
                debug_log(&self.paths, &format!("moteur de blocage installé : {status}"));
                let engine = Arc::new(*engine);
                self.filt.set_engine(engine.clone());
                *self.shared.engine.borrow_mut() = Some(engine);
                if std::mem::take(&mut self.reload_on_engine) {
                    if let Some(wv) = self.active_wv() {
                        let _ = wv.reload();
                    }
                }
                if !popups.is_empty() {
                    let mut set = filters::popup_domains(&[]);
                    set.extend(popups);
                    *self.shared.popups.borrow_mut() = set;
                }
                if !status.is_empty() {
                    self.lists_status = status;
                }
                self.panel_dirty = self.panel_kind == "shield";
            }
            Ev::ListsStatus(s) => {
                self.lists_status = s;
                self.filters_busy = false;
                self.panel_dirty = self.panel_kind == "shield";
            }
            Ev::ClearDone(msg) => {
                self.hist_message = msg;
                self.panel_dirty = self.panel_kind == "history";
            }
            Ev::Claude(req, reply) => self.on_claude(req, reply),
            Ev::ClaudeLabels(tab, labels) => {
                self.claude.labels.insert(tab, labels.into_iter().collect());
            }
            Ev::System(kind, v) => self.on_system_result(&kind, v),
            Ev::Imported(res, browser) => {
                self.import_busy = false;
                let nb = self.bookmarks.merge(res.bookmarks);
                let nh = self.history.merge(res.history, self.settings.history_days, now_ms());
                self.bookmarks.save(&self.paths.bookmarks());
                self.history.save(&self.paths.history(), self.settings.history_days);
                let mut msg = if res.sources.is_empty() {
                    format!("Rien à importer depuis {browser}.")
                } else {
                    format!("{nb} favoris et {nh} pages d'historique importés depuis {browser}.")
                };
                if self.settings.history_days > 0 && nh > 0 {
                    msg.push_str(&format!(" (Historique gardé {} jours, selon tes réglages.)", self.settings.history_days));
                }
                for e in res.errors.iter().take(3) {
                    msg.push_str(&format!(" ⚠ {e}"));
                }
                debug_log(&self.paths, &format!("import {browser} : {msg}"));
                self.import_msg = msg;
                self.panel_dirty = true;
            }
        }
    }

    // -------------------------------------------------------------- Filtres

    fn start_filters(&mut self, force_update: bool) {
        if self.filters_busy {
            return;
        }
        self.filters_busy = true;
        let dir = self.paths.filters();
        let cookies = self.settings.hide_cookie_banners;
        let user_rules = self.settings.user_rules.join("\n");
        let p = self.proxy.clone();
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let describe = |ok: usize| {
                let n = filters::LISTS.iter().filter(|l| cookies || !l.2).count();
                if ok == 0 {
                    format!("Listes de filtres : copies locales utilisées ({n} listes). Mise à jour impossible pour le moment.")
                } else {
                    format!("Listes de filtres à jour : {ok}/{n} (EasyList, EasyPrivacy, Liste FR, uBlock{}). Mise à jour automatique tous les {} jours.", if cookies { ", anti-bandeaux cookies" } else { "" }, filters::UPDATE_EVERY_DAYS)
                }
            };
            let popups_of = |dir: &Path| -> Vec<String> {
                std::fs::read_to_string(dir.join("popups.txt")).map(|t| t.lines().map(str::to_string).collect()).unwrap_or_default()
            };
            if !force_update && !user_rules.is_empty() {
                let r = filters::update_with(&dir, None, cookies, &user_rules);
                if let Some(e) = r.engine {
                    let _ = p.send_event(Ev::Engine(Box::new(e), popups_of(&dir), "Listes locales + tes règles personnelles.".into()));
                }
                if !filters::lists_need_update(&dir, cookies) {
                    let _ = p.send_event(Ev::ListsStatus("Listes de filtres à jour (cache récent), avec tes règles personnelles.".into()));
                    return;
                }
            } else if !force_update {
                if let Some(e) = filters::load_cached(&dir, cookies) {
                    let _ = p.send_event(Ev::Engine(Box::new(e), popups_of(&dir), "Listes de filtres chargées depuis le cache.".into()));
                    if !filters::lists_need_update(&dir, cookies) {
                        let _ = p.send_event(Ev::ListsStatus("Listes de filtres à jour (cache récent).".into()));
                        return;
                    }
                } else {
                    let r = filters::update(&dir, None, cookies);
                    if let Some(e) = r.engine {
                        let _ = p.send_event(Ev::Engine(Box::new(e), popups_of(&dir), String::new()));
                    }
                }
            }
            let fetch = |url: &str, dest: &Path| sys::download_url(url, dest);
            let r = filters::update_with(&dir, Some(&fetch), cookies, &user_rules);
            let status = describe(r.lists_ok);
            if let Some(e) = r.engine {
                let _ = p.send_event(Ev::Engine(Box::new(e), popups_of(&dir), status.clone()));
            }
            let _ = p.send_event(Ev::ListsStatus(status));
        });
    }

    // -------------------------------------------------------------- Disposition

    fn is_fullscreen(&self) -> bool {
        self.fs_page || self.fs_user
    }

    /// Plein écran réel : fenêtre sans bord sur tout l'écran (barre des tâches comprise),
    /// barre d'onglets et panneau masqués, la page occupe tout.
    fn apply_fullscreen(&mut self) {
        let want = self.is_fullscreen();
        let has = self.window.fullscreen().is_some();
        if want != has {
            self.window.set_fullscreen(if want { Some(tao::window::Fullscreen::Borderless(None)) } else { None });
        }
        let _ = self.toolbar.set_visible(!want);
        if let Some(p) = &self.panel {
            let _ = p.set_visible(!want);
        }
        self.layout();
        if let Some(wv) = self.tabs.get(self.active).and_then(|t| t.wv.as_ref()) {
            let _ = wv.focus();
        }
    }

    fn top_height(&self) -> f64 {
        if self.is_fullscreen() {
            return 0.0;
        }
        TAB_H + BAR_H + if self.info_visible() { INFO_H } else { 0.0 }
    }

    /// Avertissement de sécurité à afficher pour l'onglet actif (faille « élevée », non ignorée)
    fn sec_warning(&self) -> Option<String> {
        let t = self.tabs.get(self.active)?;
        if !self.settings.security_checks || t.sec_dismissed || !t.url.starts_with("http") || t.sec_url != t.url {
            return None;
        }
        let site = host_of(&t.url);
        if self.settings.security_ignored.iter().any(|s| host_matches(&site, s)) {
            return None;
        }
        let high: Vec<&str> = t.security.iter().filter(|f| f.level >= 3).map(|f| f.title.as_str()).collect();
        if high.is_empty() {
            return None;
        }
        Some(format!("⚠ Faille détectée sur {site} : {}. Évite d'y saisir mot de passe ou carte bancaire.", high.join(" · ")))
    }

    fn info_visible(&self) -> bool {
        !self.claude.pending.is_empty()
            || self.quit_notice.is_some()
            || self.sec_warning().is_some()
            || self.vols_notice.is_some()
            || self.maj_notice.is_some()
            || self.restart_notice.is_some()
            || self.dl_notice.is_some()
    }

    fn client_size(&self) -> (f64, f64) {
        let s = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
        (s.width, s.height)
    }

    fn content_rect(&self) -> Rect {
        let (w, h) = self.client_size();
        let top = self.top_height();
        let pw = if self.panel.is_some() && !self.is_fullscreen() { PANEL_W.min(w * 0.6) } else { 0.0 };
        rect(0.0, top, w - pw, h - top)
    }

    fn layout(&mut self) {
        let (w, h) = self.client_size();
        let top = self.top_height();
        let _ = self.toolbar.set_bounds(rect(0.0, 0.0, w, top));
        let cr = self.content_rect();
        if let Some(p) = &self.panel {
            let pw = PANEL_W.min(w * 0.6);
            let _ = p.set_bounds(rect(w - pw, top, pw, h - top));
        }
        for t in &self.tabs {
            if let Some(wv) = &t.wv {
                let _ = wv.set_bounds(cr);
            }
        }
    }

    // -------------------------------------------------------------- Onglets

    /// Script de performance de la page : formats vidéo décodés par la carte graphique,
    /// préchargement au survol des liens (pas en navigation privée).
    fn perf_script(&self, private: bool) -> String {
        let hw = self.hw_video.load(std::sync::atomic::Ordering::Relaxed);
        let known = hw & 4 != 0;
        let cfg = json!({
            "noAv1": self.settings.light_video && known && hw & 1 == 0,
            "noVp9": self.settings.light_video && known && hw & 2 == 0,
            "preload": self.settings.preload_links && !private,
        });
        PERF_JS.replace("__PERF__", &cfg.to_string())
    }

    fn build_webview(&self, tab: &Tab, visible: bool) -> Option<WebView> {
        let id = tab.id;
        let private = tab.private;
        let (p1, p2, p3, p4) = (self.proxy.clone(), self.proxy.clone(), self.proxy.clone(), self.proxy.clone());
        let sh = self.shared.clone();
        let ts_nw = tab.ts.clone();
        let mut own_ctx = WebContext::new(Some(self.paths.webview()));
        let builder = if self.own_env {
            WebViewBuilder::new_with_web_context(&mut own_ctx).with_additional_browser_args(self.browser_args.clone())
        } else {
            WebViewBuilder::new().with_environment(self.env.clone())
        };
        let wv = builder
            .with_incognito(private)
            .with_bounds(self.content_rect())
            .with_visible(visible)
            .with_devtools(true)
            .with_initialization_script(filters::early_script(self.settings.adblock_enabled, &self.settings.adblock_allowlist))
            .with_initialization_script(self.perf_script(private))
            .with_initialization_script(tr_script(&self.tr_nonce, self.settings.subs_fr))
            .with_document_title_changed_handler(move |t| {
                let _ = p1.send_event(Ev::Title(id, t));
            })
            .with_on_page_load_handler(move |e, url| {
                let _ = p2.send_event(Ev::Load(id, matches!(e, PageLoadEvent::Started), url));
            })
            .with_new_window_req_handler(move |url, features| {
                let opener = ts_nw.top.borrow().clone();
                if sh.is_ad_popup(&url, &opener) {
                    sh.popups_blocked.set(sh.popups_blocked.get() + 1);
                    sh.blocked_total.set(sh.blocked_total.get() + 1);
                    ts_nw.blocked.set(ts_nw.blocked.get() + 1);
                    let _ = p4.send_event(Ev::Blocked);
                    return NewWindowResponse::Deny;
                }
                if features.size.is_some() && !url.is_empty() && url != "about:blank" {
                    // vraie fenêtre secondaire (connexion Google, paiement…)
                    NewWindowResponse::Allow
                } else if url.is_empty() || url == "about:blank" {
                    NewWindowResponse::Allow
                } else {
                    let _ = p3.send_event(Ev::NewTab(url));
                    NewWindowResponse::Deny
                }
            })
            .build_as_child(&self.window);
        let wv = match wv {
            Ok(w) => w,
            Err(e) => {
                debug_log(&self.paths, &format!("création de l'onglet impossible : {e}"));
                return None;
            }
        };
        self.install_handlers(&wv, tab);
        Some(wv)
    }

    fn install_handlers(&self, wv: &WebView, tab: &Tab) {
        let id = tab.id;
        let private = tab.private;
        let core = wv.webview();

        // Traduction des scans déjà active (onglet recréé) : écoute des images reçues
        tab.ts.img_token.set(None);
        if tab.ts.scans_on.get() {
            tab.ts.img_token.set(self.image_hook(&core, &tab.ts));
        }
        // Page intégrée « Vols » : demandes de prix (vérifiées dans on_vols).
        {
            let p = self.proxy.clone();
            wv2::on_web_message(&core, move |source, msg| {
                // les images de scan envoyées par la page peuvent peser plusieurs Mo, un fichier de sous-titres quelques centaines de Ko
                let big = (msg.starts_with("{\"rng\":\"scans\"") && msg.len() < 40 * 1024 * 1024) || (msg.starts_with("{\"rng\":\"tr\"") && msg.len() < 4 * 1024 * 1024);
                if msg.len() < 64 * 1024 || big {
                    let _ = p.send_event(Ev::Vols(id, source, msg));
                }
            });
        }

        // Début de navigation : page principale + scripts anti-anti-bloqueur, anti-pop-up et YouTube.
        {
            let ts = tab.ts.clone();
            let sh = self.shared.clone();
            let filt = self.filt.clone();
            wv2::on_navigation_starting(&core, move |sender, uri| {
                if uri.starts_with("http") {
                    filt.add_first_party(&uri);
                }
                *ts.top.borrow_mut() = uri.clone();
                ts.doc_headers.borrow_mut().clear();
                ts.blocked.set(0);
                ts.seen.set(0);
                ts.domains.borrow_mut().clear();
                ts.players.borrow_mut().clear();
                ts.frames.borrow_mut().clear();
                for old in ts.frame_scripts.borrow_mut().drain(..) {
                    wv2::remove_doc_script(sender, &old);
                }
                if let Some(old) = ts.script_id.borrow_mut().take() {
                    wv2::remove_doc_script(sender, &old);
                }
                if !sh.active_for(&uri) {
                    return;
                }
                let mut js = String::new();
                if let Some(engine) = sh.engine.borrow().as_ref() {
                    if let Some(s) = filters::scriptlets_for(engine, &uri) {
                        js.push('\n');
                        js.push_str(&s);
                    }
                }
                if sh.youtube.get() && host_matches(&host_of(&uri), "youtube.com") {
                    js.push('\n');
                    js.push_str(filters::YOUTUBE_JS);
                }
                if js.is_empty() {
                    return;
                }
                let ts2 = ts.clone();
                wv2::add_doc_script(sender, &js, move |sid| {
                    *ts2.script_id.borrow_mut() = sid;
                });
            });
        }
        // Toutes les requêtes passent par le bloqueur.
        {
            let ts = tab.ts.clone();
            let sh = self.shared.clone();
            let p = self.proxy.clone();
            let report = wv2::on_resource(&core, wv.environment(), self.settings.adblock_images, move |url, rtype, referer| {
                let top = ts.top.borrow();
                ts.seen.set(ts.seen.get() + 1);
                let host = host_of(url);
                let third = !host.is_empty() && host_of(&top) != host && !host.ends_with(&format!(".{}", host_of(&top)));
                if third {
                    ts.domains.borrow_mut().entry(host.clone()).or_insert((0, 0)).0 += 1;
                }
                if !sh.active_for(&top) {
                    return wv2::Verdict::Allow;
                }
                let rtype = if rtype == "document" {
                    let strip = |u: &str| u.split('#').next().unwrap_or("").to_string();
                    if strip(&top) == strip(url) {
                        return wv2::Verdict::Allow;
                    }
                    "subdocument"
                } else {
                    rtype
                };
                // Page qui demande vraiment la ressource : un lecteur en iframe (Uqload sur anime-sama…)
                // charge ses propres scripts ; les juger « venus de la page principale » les ferait passer
                // pour des scripts tiers et bloquerait le lecteur. Le Referer indique la bonne page.
                // Sans Referer, un fichier du même site qu'une iframe ouverte est attribué à cette iframe.
                if rtype == "subdocument" {
                    let mut fr = ts.frames.borrow_mut();
                    if fr.len() > 64 {
                        fr.clear();
                    }
                    fr.insert(host.clone(), url.to_string());
                }
                let frame_src = if referer.is_none() && rtype != "subdocument" { ts.frames.borrow().get(&host).cloned() } else { None };
                let source = match referer {
                    Some(r) if rtype != "subdocument" && (r.starts_with("https://") || r.starts_with("http://")) => r,
                    _ => frame_src.as_deref().unwrap_or(top.as_str()),
                };
                let engine = sh.engine.borrow();
                let Some(e) = engine.as_ref() else { return wv2::Verdict::Allow };
                let decision = filters::decide(e, url, source, rtype);
                // Lecteurs vidéo : chaque iframe d'un autre site est suivie à part, avec ses propres règles.
                let top_host = host_of(&top);
                let same_site = |a: &str, b: &str| a == b || a.ends_with(&format!(".{b}")) || b.ends_with(&format!(".{a}"));
                if rtype == "subdocument" && !host.is_empty() && !same_site(&host, &top_host) {
                    if rustngo::players::note_frame(&mut ts.players.borrow_mut(), &host, url) && decision == Decision::Allow {
                        let _ = p.send_event(Ev::FrameRules(id, url.to_string()));
                    }
                } else {
                    let src_host = host_of(source);
                    if !src_host.is_empty() && !same_site(&src_host, &top_host) {
                        rustngo::players::note_request(&mut ts.players.borrow_mut(), &src_host, rtype, url, decision != Decision::Allow);
                    }
                }
                let verdict = match decision {
                    Decision::Allow => return wv2::Verdict::Allow,
                    Decision::Block => wv2::Verdict::Block,
                    Decision::Redirect(d) => match decode_data_url(&d) {
                        Some((mime, body)) => wv2::Verdict::Replace(mime, body),
                        None => wv2::Verdict::Block,
                    },
                };
                ts.blocked.set(ts.blocked.get() + 1);
                if third {
                    if let Some(d) = ts.domains.borrow_mut().get_mut(&host) {
                        d.1 += 1;
                    }
                }
                sh.blocked_total.set(sh.blocked_total.get() + 1);
                let _ = p.send_event(Ev::Blocked);
                verdict
            });
            {
                let ts = tab.ts.clone();
                wv2::on_response(&core, move |uri, headers| {
                    let top = ts.top.borrow();
                    let strip = |u: &str| u.split('#').next().unwrap_or("").to_string();
                    if strip(uri) == strip(&top) {
                        *ts.doc_headers.borrow_mut() = headers;
                    }
                });
            }
            debug_log(&self.paths, &format!("onglet {id} : interception {report}{}", if self.own_env { " [environnement propre]" } else { "" }));
        }
        // Masquage des emplacements publicitaires une fois la page construite.
        {
            let ts = tab.ts.clone();
            let sh = self.shared.clone();
            let scans_js = self.scans_js.clone();
            wv2::on_dom_loaded(&core, move |sender| {
                let top = ts.top.borrow().clone();
                // traduction des scans : elle continue au chapitre suivant
                if ts.scans_on.get() && top.starts_with("http") {
                    wv2::exec_quiet(sender, &scans_js);
                }
                if !sh.active_for(&top) {
                    return;
                }
                if let Some(e) = sh.engine.borrow().as_ref() {
                    if let Some(js) = filters::cosmetic_script(e, &top) {
                        wv2::exec_quiet(sender, &js);
                    }
                }
            });
        }
        {
            let p = self.proxy.clone();
            wv2::on_source_changed(&core, move |u| {
                let _ = p.send_event(Ev::Source(id, u));
            });
        }
        if !private {
            let p = self.proxy.clone();
            wv2::on_favicon(&core, move |u| {
                let _ = p.send_event(Ev::Favicon(id, u));
            });
        }
        {
            let p = self.proxy.clone();
            wv2::on_audio(&core, move |b| {
                let _ = p.send_event(Ev::Audio(id, b));
            });
        }
        {
            let p = self.proxy.clone();
            wv2::on_fullscreen(&core, move |b| {
                let _ = p.send_event(Ev::FullScreen(id, b));
            });
        }
        {
            let p = self.proxy.clone();
            wv2::on_keys(&wv.controller(), move |k| match key_action(&k) {
                Some(a) => {
                    let _ = p.send_event(Ev::Action(a));
                    true
                }
                None => {
                    // Échap quitte le plein écran F11 (sans priver la page de la touche)
                    if k.vk == 0x1B && !k.ctrl && !k.alt {
                        let _ = p.send_event(Ev::Action("escape".into()));
                    }
                    false
                }
            });
        }
        {
            let sh = self.shared.clone();
            let p = self.proxy.clone();
            wv2::on_download(
                &core,
                move |op| {
                    let n = sh.dl_next.get();
                    sh.dl_next.set(n + 1);
                    sh.dl_ops.borrow_mut().insert(n, op);
                    n
                },
                move |n, e| {
                    let msg = match e {
                        wv2::DlEvent::Start { url, path, total } => DlMsg::Start { url, path, total, private, tab: id },
                        wv2::DlEvent::Progress { received, total } => DlMsg::Progress { received, total },
                        wv2::DlEvent::State { state, path, why, resumable } => DlMsg::State { state, path, why, resumable },
                    };
                    let _ = p.send_event(Ev::Dl(n, msg));
                },
            );
        }
        wv2::set_tracking_prevention(&core, &self.settings.tracking_prevention);
    }

    /// Affiche l'onglet `i` (le crée s'il dort) et cache les autres.
    fn show_tab(&mut self, i: usize) {
        if self.fs_page {
            // changer d'onglet quitte le plein écran de la vidéo
            self.fs_page = false;
            if let Some(wv) = self.active_wv() {
                let _ = wv.evaluate_script("document.fullscreenElement&&document.exitFullscreen().catch(()=>{})");
            }
            self.window.set_fullscreen(if self.fs_user { Some(tao::window::Fullscreen::Borderless(None)) } else { None });
            let _ = self.toolbar.set_visible(!self.fs_user);
            if let Some(p) = &self.panel {
                let _ = p.set_visible(!self.fs_user);
            }
        }
        if i >= self.tabs.len() {
            return;
        }
        let busy = self.downloading_tabs();
        for (j, t) in self.tabs.iter_mut().enumerate() {
            if j != i {
                if let Some(wv) = &t.wv {
                    if j == self.active {
                        t.last_active = Instant::now();
                    }
                    let _ = wv.set_visible(false);
                    if !busy.contains(&t.id) {
                        wv2::memory_low(&wv.webview(), true);
                    }
                }
            }
        }
        self.active = i;
        if self.tabs[i].wv.is_none() {
            let wv = self.build_webview(&self.tabs[i], true);
            if let Some(wv) = &wv {
                let url = self.tabs[i].url.clone();
                let url = if url.is_empty() || url == "about:blank" { NEWTAB.to_string() } else { url };
                // Premier passage par about:blank : le filtrage est en place avant la vraie page.
                self.tabs[i].pending_url = Some(url);
                let _ = wv.load_url("about:blank");
            }
            self.tabs[i].wv = wv;
        }
        let cr = self.content_rect();
        let t = &mut self.tabs[i];
        t.suspended = false;
        t.last_active = Instant::now();
        if let Some(wv) = &t.wv {
            let _ = wv.set_bounds(cr);
            wv2::memory_low(&wv.webview(), false);
            let _ = wv.set_visible(true);
            let _ = wv.focus();
        }
        let title = if t.title.is_empty() { "Nouvel onglet".to_string() } else { t.title.clone() };
        self.window.set_title(&format!("{title} — RustNgo"));
        self.ui_dirty = true;
        if self.panel_kind == "shield" {
            self.panel_dirty = true;
        }
    }

    fn open_tab(&mut self, url: &str, private: bool, activate: bool, after_current: bool) {
        let id = self.alloc_id();
        let tab = Tab::new(id, url, "", private);
        let idx = if after_current { (self.active + 1).min(self.tabs.len()) } else { self.tabs.len() };
        self.tabs.insert(idx, tab);
        if activate {
            self.show_tab(idx);
        } else {
            if idx <= self.active {
                self.active += 1;
            }
            let wv = self.build_webview(&self.tabs[idx], false);
            if let Some(wv) = &wv {
                self.tabs[idx].pending_url = Some(url.to_string());
                let _ = wv.load_url("about:blank");
            }
            self.tabs[idx].wv = wv;
        }
        self.session_dirty = true;
        self.ui_dirty = true;
    }

    fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(i);
        self.claude.labels.remove(&tab.id);
        self.work_budget.remove(&tab.id);
        if tab.ts.scans_on.get() && !self.tabs.iter().any(|t| t.ts.scans_on.get()) {
            if let Ok(mut c) = self.scans_images.lock() {
                c.clear();
            }
        }
        if !tab.private && tab.url.starts_with("http") {
            self.closed.push(SessionTab { url: tab.url.clone(), title: tab.title.clone() });
            if self.closed.len() > 25 {
                self.closed.remove(0);
            }
        }
        // un téléchargement en cours continue : l'onglet disparaît mais sa page reste cachée jusqu'à la fin
        if self.downloading_tabs().contains(&tab.id) {
            if let Some(wv) = tab.wv {
                let _ = wv.set_visible(false);
                self.parked.push((tab.id, wv));
            }
        } else {
            drop(tab.wv);
        }
        if self.tabs.is_empty() {
            let id = self.alloc_id();
            self.tabs.push(Tab::new(id, NEWTAB, "", false));
            self.active = 0;
            self.show_tab(0);
        } else {
            let next = if i < self.active {
                self.active - 1
            } else if i == self.active {
                i.min(self.tabs.len() - 1)
            } else {
                self.active
            };
            self.active = usize::MAX; // l'ancien onglet actif n'existe plus
            self.show_tab(next);
        }
        if tab.private && !self.tabs.iter().any(|t| t.private) {
            self.end_private_session();
        }
        self.session_dirty = true;
    }

    /// Déplace un onglet à une autre place ; l'onglet actif reste le même.
    fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() {
            return;
        }
        let to = to.min(self.tabs.len() - 1);
        if from == to {
            return;
        }
        let active = self.tabs.get(self.active).map(|t| t.id);
        let t = self.tabs.remove(from);
        self.tabs.insert(to, t);
        if let Some(i) = active.and_then(|id| self.idx_of(id)) {
            self.active = i;
        }
        self.session_dirty = true;
        self.ui_dirty = true;
    }

    /// Passe l'onglet courant en navigation privée (ou l'inverse) sans changer d'onglet.
    fn toggle_private(&mut self) {
        let i = self.active;
        let Some(t) = self.tabs.get_mut(i) else { return };
        let was_private = t.private;
        let url = if t.url.starts_with("http") { t.url.clone() } else { self.settings.homepage.clone() };
        let old = t.wv.take();
        self.retire_wv(i, old);
        let t = &mut self.tabs[i];
        t.private = !was_private;
        t.ts = Rc::new(TabShared::default());
        t.favicon.clear();
        t.audio = false;
        t.muted = false;
        t.url = url;
        self.show_tab(i);
        if was_private && !self.tabs.iter().any(|t| t.private) {
            self.end_private_session();
        }
    }

    /// Fin de la session privée : les fichiers téléchargés en privé (non conservés) sont effacés.
    fn end_private_session(&mut self) {
        if !self.settings.private_downloads_delete {
            return;
        }
        for id in self.downloads.private_to_delete() {
            if let Some(op) = self.shared.dl_ops.borrow_mut().remove(&id) {
                wv2::cancel_download(&op);
            }
            if let Some(d) = self.downloads.get_mut(id) {
                let ok = sys::delete_file(Path::new(&d.path), false);
                if ok {
                    d.state = DlState::Deleted;
                }
            }
        }
        self.downloads.items.retain(|d| !(d.private && !d.keep && d.state == DlState::Deleted));
        self.downloads.dirty = true;
        self.panel_dirty = self.panel_kind == "downloads";
    }

    fn active_wv(&self) -> Option<&WebView> {
        self.tabs.get(self.active).and_then(|t| t.wv.as_ref())
    }

    fn navigate(&mut self, text: &str, new_tab: bool) {
        let url = to_url(text, &self.settings.search_engine);
        if url.is_empty() {
            return;
        }
        if new_tab {
            let private = self.tabs.get(self.active).map(|t| t.private).unwrap_or(false);
            self.open_tab(&url, private, true, true);
            return;
        }
        let i = self.active;
        if let Some(t) = self.tabs.get_mut(i) {
            t.url = url.clone();
        }
        if self.tabs[i].wv.is_none() {
            self.show_tab(i);
        } else if let Some(wv) = self.active_wv() {
            let _ = wv.load_url(&url);
            let _ = wv.focus();
        }
        self.ui_dirty = true;
    }

    fn action(&mut self, a: &str) {
        match a {
            "scans" => {
                if let Some(t) = self.tabs.get(self.active) {
                    let on = !t.ts.scans_on.get();
                    t.ts.scans_on.set(on);
                    if let Some(wv) = &t.wv {
                        let js = if on { self.scans_js.as_str().to_string() } else { "window.__rngScans&&window.__rngScans.stop()".to_string() };
                        wv2::exec_quiet(&wv.webview(), &js);
                    }
                    self.ui_dirty = true;
                }
                let a = self.active;
                self.sync_image_hook(a);
            }
            "nouveautes" => {
                // un seul onglet « Nouveautés » : on y revient s'il existe déjà
                if let Some(i) = self.tabs.iter().position(|t| t.url == NOUVEAUTES) {
                    self.show_tab(i);
                } else {
                    let private = self.tabs.get(self.active).map(|t| t.private).unwrap_or(false);
                    self.open_tab(NOUVEAUTES, private, true, true);
                }
            }
            "vols" => {
                // un seul onglet « Vols » : on y revient s'il existe déjà
                if let Some(i) = self.tabs.iter().position(|t| t.url == VOLS) {
                    self.show_tab(i);
                } else {
                    let private = self.tabs.get(self.active).map(|t| t.private).unwrap_or(false);
                    self.open_tab(VOLS, private, true, true);
                }
            }
            "newTab" => {
                self.open_tab(NEWTAB, false, true, false);
                self.focus_address();
            }
            "star" => self.toggle_star(),
            "fullscreen" => {
                if self.is_fullscreen() {
                    if self.fs_page {
                        if let Some(wv) = self.active_wv() {
                            let _ = wv.evaluate_script("document.fullscreenElement&&document.exitFullscreen().catch(()=>{})");
                        }
                    }
                    self.fs_page = false;
                    self.fs_user = false;
                } else {
                    self.fs_user = true;
                }
                self.apply_fullscreen();
            }
            "closeTab" => self.close_tab(self.active),
            "reopenTab" => {
                if let Some(t) = self.closed.pop() {
                    self.open_tab(&t.url, false, true, true);
                }
            }
            "togglePrivate" => self.toggle_private(),
            "focusAddress" => self.focus_address(),
            "tabSearch" => {
                // Ctrl+Maj+A : la barre d'adresse liste les onglets ouverts, la frappe les filtre
                let _ = self.toolbar.focus();
                let _ = self.toolbar.evaluate_script("TABSEARCH()");
            }
            "focusPage" => {
                if let Some(wv) = self.active_wv() {
                    let _ = wv.focus();
                }
            }
            "history" | "downloads" | "settings" | "shield" | "system" | "claude" | "bookmarks" => self.toggle_panel(a),
            "nextTab" => {
                let n = (self.active + 1) % self.tabs.len();
                self.show_tab(n);
            }
            "prevTab" => {
                let n = (self.active + self.tabs.len() - 1) % self.tabs.len();
                self.show_tab(n);
            }
            "moveTabLeft" if self.active > 0 => self.move_tab(self.active, self.active - 1),
            "moveTabRight" => self.move_tab(self.active, self.active + 1),
            "reload" => {
                if let Some(wv) = self.active_wv() {
                    let _ = wv.reload();
                }
            }
            "escape" => {
                if self.fs_user && !self.fs_page {
                    self.fs_user = false;
                    self.apply_fullscreen();
                } else {
                    self.close_panel();
                }
            }
            _ => {
                if let Some(n) = a.strip_prefix("tab").and_then(|n| n.parse::<usize>().ok()) {
                    let i = if n == 9 { self.tabs.len() - 1 } else { (n - 1).min(self.tabs.len() - 1) };
                    self.show_tab(i);
                }
            }
        }
    }

    // -------------------------------------------------------------- Suggestions de la barre d'adresse

    fn suggest_for(&mut self, q: &str, complete: bool, tabs_only: bool) {
        let active = self.tabs.get(self.active).map(|t| t.id);
        let tabs: Vec<(u32, String, String)> = self
            .tabs
            .iter()
            .filter(|t| Some(t.id) != active && (t.url.starts_with("http") || is_internal(&t.url)))
            .map(|t| (t.id, t.title.clone(), if is_internal(&t.url) { String::new() } else { t.url.clone() }))
            .collect();
        let mut items = rustngo::store::omnibox(q, &tabs, &self.bookmarks.items, &self.history, tabs_only, 8);
        // saisie semi-automatique : l'adresse connue qui commence par ce qui est tapé complète la frappe,
        // et devient ce que fait Entrée
        if complete && !tabs_only && !q.contains(' ') && q.chars().count() >= 2 {
            let fq = rustngo::store::fold(q);
            if let Some(pos) = items.iter().position(|s| matches!(s.kind, "hist" | "fav") && rustngo::store::bare_url(&s.url.to_lowercase()).starts_with(fq.as_str())) {
                let hit = items.remove(pos);
                let _ = self.toolbar.evaluate_script(&format!("SUG({},{})", json!(q), json!(hit.url)));
                let bare = rustngo::store::bare_url(&hit.url).trim_end_matches('/').to_string();
                items[0] = rustngo::store::Sugg { kind: "go", title: bare, url: hit.url, tab: None, act: String::new() };
            }
        }
        self.sugg_q = q.to_string();
        self.sugg = items;
        let _ = self.toolbar.evaluate_script(&format!("SUGS({},{})", json!(q), json!(self.sugg)));
        if self.sugg.is_empty() || (q.is_empty() && !tabs_only) {
            self.hide_suggest();
            return;
        }
        if self.suggest.is_none() {
            let p = self.proxy.clone();
            self.suggest = WebViewBuilder::new()
                .with_environment(self.env.clone())
                .with_custom_protocol("rustngo".into(), serve_ui)
                .with_url("rustngo://localhost/suggest.html")
                .with_visible(false)
                .with_focused(false)
                .with_bounds(rect(0.0, 0.0, 10.0, 10.0))
                .with_ipc_handler(move |req| {
                    if ui_origin_ok(req.uri()) {
                        let _ = p.send_event(Ev::Toolbar(req.into_body()));
                    }
                })
                .with_browser_accelerator_keys(false)
                .build_as_child(&self.window)
                .ok();
        }
        self.render_suggest();
    }

    /// Affiche la liste juste sous la barre d'adresse, par-dessus la page, sans lui prendre le clavier.
    fn render_suggest(&self) {
        let Some(wv) = &self.suggest else { return };
        if self.sugg.is_empty() {
            return;
        }
        let (x, w, y) = self.sugg_at;
        let (cw, ch) = self.client_size();
        let width = w.max(320.0).min(cw - x.max(0.0));
        let height = (self.sugg.len() as f64 * 36.0 + 10.0).min(ch - y - 4.0);
        let _ = wv.set_bounds(rect(x.max(0.0), y + 1.0, width, height.max(40.0)));
        let _ = wv.evaluate_script(&format!("R({},{},0)", json!(self.sugg_q), json!(self.sugg)));
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW};
            let _ = SetWindowPos(wv.hwnd(), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = wv.controller().SetIsVisible(true);
        }
    }

    fn hide_suggest(&self) {
        if let Some(wv) = &self.suggest {
            let _ = wv.set_visible(false);
        }
    }

    fn pick_suggest(&mut self, i: usize, new_tab: bool) {
        self.hide_suggest();
        let Some(s) = self.sugg.get(i).cloned() else { return };
        let _ = self.toolbar.evaluate_script("BLUR()");
        match s.kind {
            "tab" => {
                if let Some(idx) = s.tab.and_then(|id| self.idx_of(id)) {
                    self.show_tab(idx);
                }
            }
            "cmd" => match s.act.strip_prefix("panel:") {
                Some(p) => {
                    if !(self.panel.is_some() && self.panel_kind == p) {
                        self.toggle_panel(p);
                    }
                }
                None => self.action(&s.act),
            },
            "search" => self.navigate(&s.title, new_tab),
            _ => self.navigate(&s.url, new_tab),
        }
    }

    fn focus_address(&self) {
        let _ = self.toolbar.focus();
        let _ = self.toolbar.evaluate_script("FOCUS()");
    }

    // -------------------------------------------------------------- Barre d'outils

    fn toggle_star(&mut self) {
        let Some(t) = self.tabs.get(self.active) else { return };
        if !t.url.starts_with("http") {
            return;
        }
        let (url, title) = (t.url.clone(), t.title.clone());
        self.bookmarks.toggle(&url, &title, now_ms());
        self.bookmarks.save(&self.paths.bookmarks());
        self.ui_dirty = true;
        if self.panel_kind == "bookmarks" {
            self.panel_dirty = true;
        }
    }

    /// Page « Nouvel onglet » : recherche + tes favoris + tes sites les plus visités.
    fn newtab_html(&self) -> String {
        let mut counts: HashMap<String, (usize, String, String)> = HashMap::new();
        for e in self.history.entries.iter().rev().take(5000) {
            let host = host_of(&e.url);
            if host.is_empty() {
                continue;
            }
            let c = counts.entry(host.clone()).or_insert((0, String::new(), String::new()));
            c.0 += 1;
            if c.1.is_empty() {
                let origin = e.url.split('/').take(3).collect::<Vec<_>>().join("/");
                c.1 = origin;
                c.2 = e.title.clone();
            }
        }
        let mut top: Vec<(String, (usize, String, String))> = counts.into_iter().collect();
        top.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
        let top: Vec<Value> = top.into_iter().take(10).map(|(h, (_, u, _))| json!({"u": u, "t": h})).collect();
        let favs: Vec<Value> = self.bookmarks.items.iter().take(20).map(|b| json!({"u": b.url, "t": b.title})).collect();
        let now = now_ms();
        let read: Vec<Value> = self
            .reading
            .items
            .iter()
            .take(6)
            .map(|r| json!({"u": r.url, "t": r.title, "f": r.frac, "ago": now.saturating_sub(r.ts) / 60_000}))
            .collect();
        let engine = match self.settings.search_engine.as_str() {
            "duckduckgo" => ("https://duckduckgo.com/", "DuckDuckGo"),
            "qwant" => ("https://www.qwant.com/", "Qwant"),
            "bing" => ("https://www.bing.com/search", "Bing"),
            "ecosia" => ("https://www.ecosia.org/search", "Ecosia"),
            "brave" => ("https://search.brave.com/search", "Brave Search"),
            _ => ("https://www.google.com/search", "Google"),
        };
        NEWTAB_HTML
            .replace("__ACTION__", engine.0)
            .replace("__ENGINE__", engine.1)
            .replace("__DATA__", &json!({"top": top, "favs": favs, "read": read}).to_string().replace("</", "<\\/"))
    }

    fn push_ui(&mut self) {
        let Some(a) = self.tabs.get(self.active) else { return };
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .map(|t| {
                json!({
                    "id": t.id, "title": t.title, "url": t.url, "private": t.private, "loading": t.loading && t.wv.is_some(),
                    "audio": t.audio, "muted": t.muted, "favicon": if t.private { "" } else { &t.favicon },
                    "sleeping": t.wv.is_none() || t.suspended,
                })
            })
            .collect();
        let (can_back, can_fwd) = a
            .wv
            .as_ref()
            .map(|w| (w.can_go_back().unwrap_or(false), w.can_go_forward().unwrap_or(false)))
            .unwrap_or((false, false));
        let host = host_of(&a.url);
        let site_allowed = !host.is_empty() && self.settings.adblock_allowlist.iter().any(|p| host_matches(&host, p));
        let state = json!({
            "tabs": tabs, "active": a.id, "url": display_url(&a.url), "private": a.private, "loading": a.loading,
            "canBack": can_back, "canForward": can_fwd, "scans": a.ts.scans_on.get(),
            "bookmarked": self.bookmarks.contains(&a.url),
            "adblock": self.settings.adblock_enabled, "siteAllowed": site_allowed, "blocked": a.ts.blocked.get(),
            "downloads": self.downloads.active_count(), "panel": if self.panel.is_some() { self.panel_kind.as_str() } else { "" },
            "info": match self.claude.pending.front() {
                Some(p) => Some(json!({"text": p.text, "site": !p.host.is_empty(), "kind": "claude"})),
                None if self.quit_notice.is_some() => self.quit_notice.as_ref().map(|text| json!({"text": text, "site": false, "kind": "quit"})),
                None => self
                    .sec_warning()
                    .map(|text| json!({"text": text, "site": true, "kind": "sec"}))
                    .or_else(|| self.vols_notice.as_ref().map(|text| json!({"text": text, "site": false, "kind": "vols"})))
                    .or_else(|| self.maj_notice.as_ref().map(|text| json!({"text": text, "site": false, "kind": "maj"})))
                    .or_else(|| self.restart_notice.as_ref().map(|text| json!({"text": text, "site": false, "kind": "restart"})))
                    .or_else(|| self.dl_notice.as_ref().map(|(text, _)| json!({"text": text, "site": true, "kind": "dl"}))),
            },
            "sec": self.tabs.get(self.active).filter(|t| t.sec_url == t.url).map(|t| t.security.iter().map(|f| f.level).max().unwrap_or(0)).unwrap_or(0),
            "secChecked": self.tabs.get(self.active).map(|t| t.sec_url == t.url && t.url.starts_with("http")).unwrap_or(false),
            "claudeOn": self.settings.claude_enabled, "claudePending": self.claude.pending.len(),
        });
        let _ = self.toolbar.evaluate_script(&format!("U({state})"));
    }

    fn on_toolbar(&mut self, msg: &str) {
        let Ok(m) = serde_json::from_str::<Value>(msg) else { return };
        let t = m["t"].as_str().unwrap_or("");
        let id = m["id"].as_u64().unwrap_or(0) as u32;
        match t {
            "ready" => {
                self.ui_dirty = true;
                self.last_ui = Instant::now() - Duration::from_secs(1);
                self.record_webview_pids();
            }
            "jsError" => debug_log(&self.paths, &format!("barre : {}", m["m"])),
            "activate" => {
                if let Some(i) = self.idx_of(id) {
                    self.show_tab(i);
                }
            }
            "close" => {
                if let Some(i) = self.idx_of(id) {
                    self.close_tab(i);
                }
            }
            // onglet glissé à la souris vers une autre place
            "moveTab" => {
                if let Some(i) = self.idx_of(id) {
                    let to = m["to"].as_u64().unwrap_or(i as u64) as usize;
                    self.move_tab(i, to);
                }
                self.ui_dirty = true;
            }
            "mute" => {
                if let Some(i) = self.idx_of(id) {
                    let t = &mut self.tabs[i];
                    t.muted = !t.muted;
                    if let Some(wv) = &t.wv {
                        wv2::set_muted(&wv.webview(), t.muted);
                    }
                    self.ui_dirty = true;
                }
            }
            "back" => {
                if let Some(wv) = self.active_wv() {
                    let _ = wv.go_back();
                }
            }
            "forward" => {
                if let Some(wv) = self.active_wv() {
                    let _ = wv.go_forward();
                }
            }
            "reload" => self.action("reload"),
            "stop" => {
                if let Some(wv) = self.active_wv() {
                    wv2::stop(&wv.webview());
                }
            }
            "home" => {
                let home = self.settings.homepage.clone();
                self.navigate(&home, false);
            }
            "go" => {
                self.hide_suggest();
                let text = m["text"].as_str().unwrap_or("").to_string();
                self.navigate(&text, m["newTab"].as_bool().unwrap_or(false));
            }
            "suggest" => {
                let q: String = m["q"].as_str().unwrap_or("").chars().take(500).collect();
                let tabs_only = m["tabs"].as_bool().unwrap_or(false);
                self.sugg_at = (m["x"].as_f64().unwrap_or(0.0), m["w"].as_f64().unwrap_or(0.0), m["y"].as_f64().unwrap_or(0.0));
                self.suggest_for(&q, m["ac"].as_bool().unwrap_or(false), tabs_only);
            }
            "suggSel" => {
                if let Some(wv) = &self.suggest {
                    let _ = wv.evaluate_script(&format!("SEL({})", m["i"].as_u64().unwrap_or(0)));
                }
            }
            "suggHide" => self.hide_suggest(),
            "suggReady" => self.render_suggest(),
            "pick" => {
                let i = m["i"].as_u64().unwrap_or(0) as usize;
                let new_tab = m["newTab"].as_bool().unwrap_or(false);
                self.pick_suggest(i, new_tab);
            }
            "panel" => {
                let name = m["name"].as_str().unwrap_or("").to_string();
                self.toggle_panel(&name);
            }
            "action" => {
                let a = m["a"].as_str().unwrap_or("").to_string();
                self.action(&a);
            }
            "info" => {
                let answer = m["answer"].as_str().unwrap_or("deny").to_string();
                if !self.claude.pending.is_empty() {
                    self.claude_answer(&answer);
                } else if self.quit_notice.is_some() {
                    // « Quitter quand même » ou « Continuer les téléchargements »
                    self.quit_notice = None;
                    if answer == "allow" {
                        self.quit_requested = true;
                    }
                    self.layout();
                    self.ui_dirty = true;
                } else if self.sec_warning().is_none() && self.vols_notice.is_none() && self.maj_notice.is_none() && self.restart_notice.is_none() && self.dl_notice.is_some() {
                    // téléchargement terminé : « Ouvrir », « Afficher dans le dossier » ou « Fermer »
                    if let Some((_, id)) = self.dl_notice.take() {
                        if let Some(d) = self.downloads.items.iter().find(|d| d.id == id) {
                            match answer.as_str() {
                                "allow" => sys::open_path(&d.path),
                                "always" => sys::show_in_folder(&d.path),
                                _ => {}
                            }
                        }
                    }
                    self.layout();
                    self.ui_dirty = true;
                } else if self.sec_warning().is_none() && self.vols_notice.is_some() {
                    // baisse de prix : « Voir les vols » ou « Fermer »
                    self.vols_notice = None;
                    if answer == "allow" {
                        self.action("vols");
                    }
                    self.layout();
                    self.ui_dirty = true;
                } else if self.sec_warning().is_none() && self.vols_notice.is_none() && self.maj_notice.is_none() && self.restart_notice.is_some() {
                    // nouvelle version prête : « Redémarrer » ou « Plus tard »
                    if answer == "allow" {
                        self.restart_requested = true;
                    } else {
                        self.restart_dismissed = self.restart_notice.take();
                    }
                    self.restart_notice = None;
                    self.layout();
                    self.ui_dirty = true;
                } else if self.sec_warning().is_none() && self.maj_notice.is_some() {
                    // après une mise à jour : « Voir les nouveautés » ou « Fermer »
                    self.maj_notice = None;
                    if answer == "allow" {
                        self.action("nouveautes");
                    }
                    self.layout();
                    self.ui_dirty = true;
                } else if let Some(t) = self.tabs.get_mut(self.active) {
                    match answer.as_str() {
                        // « Voir le détail » : panneau du bouclier (section Sécurité)
                        "allow" => {
                            t.sec_dismissed = true;
                            if !(self.panel.is_some() && self.panel_kind == "shield") {
                                self.toggle_panel("shield");
                            }
                        }
                        // « Ne plus avertir pour ce site »
                        "always" => {
                            let site = host_of(&t.url);
                            t.sec_dismissed = true;
                            if !site.is_empty() && !self.settings.security_ignored.contains(&site) {
                                self.settings.security_ignored.push(site);
                                let _ = save_json(&self.paths.settings(), &self.settings);
                            }
                        }
                        _ => t.sec_dismissed = true,
                    }
                    self.layout();
                    self.ui_dirty = true;
                }
            }
            "star" => self.toggle_star(),
            _ => {}
        }
    }

    // -------------------------------------------------------------- Panneau latéral

    fn toggle_panel(&mut self, kind: &str) {
        if self.panel.is_some() && self.panel_kind == kind {
            self.close_panel();
            return;
        }
        self.panel_kind = kind.to_string();
        if self.panel.is_none() {
            let p = self.proxy.clone();
            let (w, h) = self.client_size();
            let top = self.top_height();
            let pw = PANEL_W.min(w * 0.6);
            self.panel = WebViewBuilder::new()
                .with_environment(self.env.clone())
                .with_custom_protocol("rustngo".into(), serve_ui)
                .with_url("rustngo://localhost/panel.html")
                .with_bounds(rect(w - pw, top, pw, h - top))
                .with_ipc_handler(move |req| {
                    if ui_origin_ok(req.uri()) {
                        let _ = p.send_event(Ev::Panel(req.into_body()));
                    }
                })
                .with_browser_accelerator_keys(false)
                .build_as_child(&self.window)
                .ok();
            self.layout();
        } else {
            self.push_panel();
            if let Some(p) = &self.panel {
                let _ = p.focus();
            }
        }
        self.ui_dirty = true;
    }

    fn close_panel(&mut self) {
        if self.panel.take().is_some() {
            self.panel_kind.clear();
            self.layout();
            self.ui_dirty = true;
            if let Some(wv) = self.active_wv() {
                let _ = wv.focus();
            }
        }
    }

    fn panel_data(&self) -> Value {
        let active = self.tabs.get(self.active);
        match self.panel_kind.as_str() {
            "downloads" => {
                let items: Vec<&Download> = self.downloads.items.iter().rev().collect();
                json!({"items": items, "recycle": self.settings.use_recycle_bin})
            }
            "history" => {
                let items = self.history.search(&self.hist_query, 400);
                json!({"items": items, "sessionOnly": self.settings.history_days == 0, "message": self.hist_message})
            }
            "shield" => {
                let url = active.map(|t| t.url.as_str()).unwrap_or("");
                let host = host_of(url);
                let s = &self.settings;
                json!({
                    "host": host, "private": active.map(|t| t.private).unwrap_or(false),
                    "adblock": s.adblock_enabled,
                    "siteAllowed": !host.is_empty() && s.adblock_allowlist.iter().any(|p| host_matches(&host, p)),
                    "trusted": !host.is_empty() && s.trusted_sites.iter().any(|p| host_matches(&host, p)),
                    "blockedPage": active.map(|t| t.ts.blocked.get()).unwrap_or(0),
                    "blockedTotal": self.shared.blocked_total.get(),
                    "netBlocked": self.filt.blocked.load(std::sync::atomic::Ordering::Relaxed),
                    "netRecent": self.filt.recent_blocked().into_iter().take(25).collect::<Vec<_>>(),
                    "netMode": match (self.filt_port, self.filt_full) { (None, _) => "inactif", (Some(_), true) => "complet", (Some(_), false) => "ciblé" },
                    "secOn": self.settings.security_checks,
                    "secChecked": self.tabs.get(self.active).map(|t| t.sec_url == t.url && t.url.starts_with("http")).unwrap_or(false),
                    "secIgnored": self.tabs.get(self.active).map(|t| { let h = host_of(&t.url); self.settings.security_ignored.iter().any(|s| host_matches(&h, s)) }).unwrap_or(false),
                    "security": self.tabs.get(self.active).filter(|t| t.sec_url == t.url).map(|t| t.security.iter().map(|f| json!({"level": f.level, "name": rustngo::security::level_name(f.level), "title": f.title, "detail": f.detail})).collect::<Vec<_>>()).unwrap_or_default(),
                    "youtube": s.adblock_youtube, "cookieBanners": s.hide_cookie_banners,
                    "tracking": s.tracking_prevention, "clearCookies": s.clear_cookies_on_exit,
                    "lists": self.lists_status,
                    "seen": active.map(|t| t.ts.seen.get()).unwrap_or(0),
                    "page": active.map(|t| t.url.clone()).unwrap_or_default(),
                    "version": env!("CARGO_PKG_VERSION"),
                    "players": active.map(|t| t.ts.players.borrow().iter().map(|p| json!({
                        "name": p.name, "host": p.host, "url": p.url, "requests": p.requests, "blocked": p.blocked,
                        "samples": p.samples.iter().map(|(k, u)| json!([k, u])).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>()).unwrap_or_default(),
                    "domains": active.map(|t| {
                        let mut v: Vec<(String, (u32, u32))> = t.ts.domains.borrow().iter().map(|(k, v)| (k.clone(), *v)).collect();
                        v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
                        v.into_iter().take(40).map(|(h, (n, b))| {
                            let rule = format!("||{h}^$third-party");
                            json!({"host": h, "n": n, "blocked": b, "user": s.user_rules.contains(&rule)})
                        }).collect::<Vec<_>>()
                    }).unwrap_or_default(),
                })
            }
            "settings" => json!({
                "settings": self.settings, "version": env!("CARGO_PKG_VERSION"),
                "defaultBrowser": {"registered": default_browser::is_registered(), "isDefault": default_browser::is_default()},
                "engine": wry::webview_version().unwrap_or_default(), "dataDir": self.paths.config.to_string_lossy(),
            }),
            "bookmarks" => {
                let local = sys::env_dir("LOCALAPPDATA", ".");
                let browsers: Vec<&str> = rustngo::import::BROWSERS
                    .iter()
                    .filter(|(_, rel)| !rustngo::import::profiles(&local.join(rel)).is_empty())
                    .map(|(n, _)| *n)
                    .collect();
                json!({"items": self.bookmarks.items, "browsers": browsers, "message": self.import_msg, "busy": self.import_busy})
            }
            "system" => self.system_data(),
            "claude" => self.claude_data(),
            _ => json!({}),
        }
    }

    fn push_panel(&mut self) {
        if let Some(p) = &self.panel {
            let js = format!("P({},{})", json!(self.panel_kind), self.panel_data());
            let _ = p.evaluate_script(&js);
        }
    }

    fn on_panel(&mut self, msg: &str) {
        let Ok(m) = serde_json::from_str::<Value>(msg) else { return };
        let t = m["t"].as_str().unwrap_or("");
        let id = m["id"].as_u64().unwrap_or(0);
        match t {
            "ready" => self.push_panel(),
            "jsError" => debug_log(&self.paths, &format!("panneau : {}", m["m"])),
            "close" => self.close_panel(),
            "open" => {
                let url = m["url"].as_str().unwrap_or("").to_string();
                self.navigate(&url, m["newTab"].as_bool().unwrap_or(false));
            }
            // Téléchargements
            "dlFolder" => {
                let dir = self
                    .downloads
                    .items
                    .iter()
                    .rev()
                    .find_map(|d| Path::new(&d.path).parent().map(Path::to_path_buf))
                    .unwrap_or_else(|| sys::env_dir("USERPROFILE", ".").join("Downloads"));
                sys::open_path(&dir.to_string_lossy());
            }
            "dlOpen" | "dlShow" => {
                if let Some(d) = self.downloads.items.iter().find(|d| d.id == id) {
                    if t == "dlOpen" {
                        sys::open_path(&d.path);
                    } else {
                        sys::show_in_folder(&d.path);
                    }
                }
            }
            "dlCancel" => {
                if let Some(op) = self.shared.dl_ops.borrow().get(&id) {
                    wv2::cancel_download(op);
                }
            }
            "dlPause" => {
                if let Some(op) = self.shared.dl_ops.borrow().get(&id) {
                    wv2::pause_download(op);
                }
            }
            "dlResume" => {
                // reprise là où il s'était arrêté ; sinon on le relance depuis son adresse
                let resumed = self.shared.dl_ops.borrow().get(&id).map(wv2::resume_download).unwrap_or(false);
                if !resumed {
                    if let Some(url) = self.downloads.items.iter().find(|d| d.id == id).map(|d| d.url.clone()) {
                        self.download_again(&url);
                    }
                }
            }
            "dlRetry" => {
                if let Some(url) = self.downloads.items.iter().find(|d| d.id == id).map(|d| d.url.clone()) {
                    self.download_again(&url);
                }
            }
            "dlDelete" => {
                let recycle = self.settings.use_recycle_bin;
                if let Some(d) = self.downloads.get_mut(id) {
                    if sys::delete_file(Path::new(&d.path), recycle && !d.private) {
                        d.state = DlState::Deleted;
                    }
                }
                self.downloads.dirty = true;
                self.panel_dirty = true;
            }
            "dlKeep" => {
                if let Some(d) = self.downloads.get_mut(id) {
                    d.keep = true;
                }
                self.downloads.dirty = true;
                self.panel_dirty = true;
            }
            "dlForget" => {
                self.downloads.items.retain(|d| d.id != id || d.state == DlState::Progress);
                self.downloads.dirty = true;
                self.panel_dirty = true;
            }
            "dlClean" => {
                let days = m["days"].as_u64().unwrap_or(7) as u32;
                self.clean_downloads(days);
            }
            // Historique
            "histQuery" => {
                self.hist_query = m["q"].as_str().unwrap_or("").to_string();
                self.panel_dirty = true;
            }
            "histDel" => {
                let url = m["url"].as_str().unwrap_or("");
                let ts = m["ts"].as_u64().unwrap_or(0);
                self.history.remove(url, ts);
                self.panel_dirty = true;
            }
            "clearData" => self.clear_data(&m),
            // Réglages et bouclier
            "set" => {
                let key = m["key"].as_str().unwrap_or("").to_string();
                self.set_setting(&key, m["value"].clone());
            }
            "siteAllow" => {
                let host = self.tabs.get(self.active).map(|t| host_of(&t.url)).unwrap_or_default();
                if !host.is_empty() {
                    let mut list = self.settings.adblock_allowlist.clone();
                    list.retain(|p| !host_matches(&host, p));
                    if m["allow"].as_bool().unwrap_or(false) {
                        list.push(host);
                    }
                    self.set_setting("adblock_allowlist", json!(list));
                }
            }
            "siteTrust" => {
                let host = self.tabs.get(self.active).map(|t| host_of(&t.url)).unwrap_or_default();
                if !host.is_empty() {
                    let mut list = self.settings.trusted_sites.clone();
                    list.retain(|p| !host_matches(&host, p));
                    if m["trust"].as_bool().unwrap_or(false) {
                        list.push(host);
                    }
                    self.set_setting("trusted_sites", json!(list));
                }
            }
            "nouveautes" => {
                self.close_panel();
                self.action("nouveautes");
            }
            "makeDefault" => {
                if let Ok(exe) = std::env::current_exe() {
                    default_browser::register(&exe);
                }
                default_browser::open_settings();
                self.panel_dirty = true;
            }
            "secUnignore" => {
                if let Some(t) = self.tabs.get(self.active) {
                    let h = host_of(&t.url);
                    let mut list = self.settings.security_ignored.clone();
                    list.retain(|p| !host_matches(&h, p));
                    self.set_setting("security_ignored", json!(list));
                    if let Some(t) = self.tabs.get_mut(self.active) {
                        t.sec_dismissed = false;
                    }
                    self.layout();
                    self.ui_dirty = true;
                    self.panel_dirty = true;
                }
            }
            "blockDomain" => {
                let host = m["host"].as_str().unwrap_or("").trim().to_ascii_lowercase();
                if !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') {
                    let rule = format!("||{host}^$third-party");
                    let mut rules = self.settings.user_rules.clone();
                    rules.retain(|r| r != &rule);
                    if m["on"].as_bool().unwrap_or(true) {
                        rules.push(rule);
                    }
                    self.settings.user_rules = rules;
                    let _ = save_json(&self.paths.settings(), &self.settings);
                    self.lists_status = "Application de tes règles…".into();
                    self.reload_on_engine = true;
                    self.filters_busy = false;
                    self.start_filters(false);
                    self.panel_dirty = true;
                }
            }
            "bmDel" => {
                let url = m["url"].as_str().unwrap_or("").to_string();
                self.bookmarks.remove(&url);
                self.bookmarks.save(&self.paths.bookmarks());
                self.panel_dirty = true;
                self.ui_dirty = true;
            }
            "import" => {
                let browser = m["browser"].as_str().unwrap_or("").to_string();
                if !self.import_busy && rustngo::import::BROWSERS.iter().any(|(n, _)| *n == browser) {
                    self.import_busy = true;
                    self.import_msg = format!("Import depuis {browser} en cours…");
                    self.panel_dirty = true;
                    let p = self.proxy.clone();
                    let tmp = self.paths.data.join("tmp");
                    std::thread::spawn(move || {
                        let local = sys::env_dir("LOCALAPPDATA", ".");
                        let res = rustngo::import::import_browser(&local, &browser, &tmp, 50_000);
                        let _ = p.send_event(Ev::Imported(Box::new(res), browser));
                    });
                }
            }
            "updateLists" => {
                self.lists_status = "Mise à jour des listes en cours…".into();
                self.panel_dirty = true;
                self.start_filters(true);
            }
            _ if t.starts_with("sys") => self.on_system_msg(t, &m),
            _ if t.starts_with("claude") => self.on_claude_msg(t, &m),
            _ => {}
        }
    }

    fn set_setting(&mut self, key: &str, value: Value) {
        let mut v = serde_json::to_value(&self.settings).unwrap_or_default();
        if v.get(key).is_none() {
            return;
        }
        v[key] = value;
        let Ok(new) = serde_json::from_value::<Settings>(v) else { return };
        let old = std::mem::replace(&mut self.settings, new);
        let s = &self.settings;
        self.tr_mode.store(local::mode_of(&s.translator), std::sync::atomic::Ordering::Relaxed);
        self.shared.adblock.set(s.adblock_enabled);
        self.shared.youtube.set(s.adblock_youtube);
        *self.shared.allow.borrow_mut() = s.adblock_allowlist.clone();
        let reload = old.adblock_enabled != s.adblock_enabled || old.adblock_allowlist != s.adblock_allowlist || old.adblock_youtube != s.adblock_youtube;
        if old.tracking_prevention != s.tracking_prevention {
            wv2::set_tracking_prevention(&self.toolbar.webview(), &s.tracking_prevention);
            for t in &self.tabs {
                if let Some(wv) = &t.wv {
                    wv2::set_tracking_prevention(&wv.webview(), &s.tracking_prevention);
                }
            }
        }
        if old.history_days != s.history_days {
            self.history.prune(s.history_days, now_ms());
            self.history.dirty = true;
            self.history.save(&self.paths.history(), s.history_days);
        }
        let rebuild_filters = old.hide_cookie_banners != s.hide_cookie_banners;
        let claude_changed = old.claude_enabled != s.claude_enabled;
        let _ = save_json(&self.paths.settings(), &self.settings);
        if rebuild_filters {
            self.start_filters(false);
        }
        if claude_changed {
            self.claude_sync();
            if self.panel_kind == "claude" {
                self.panel_dirty = true;
            }
        }
        if reload {
            // Recrée l'onglet actif pour que la garde anti-pubs prenne en compte le nouveau réglage.
            let i = self.active;
            if let Some(t) = self.tabs.get_mut(i) {
                if t.url.starts_with("http") {
                    let old = t.wv.take();
                    t.ts = Rc::new(TabShared::default());
                    self.retire_wv(i, old);
                    self.show_tab(i);
                }
            }
        }
        self.ui_dirty = true;
        if self.panel_kind == "shield" {
            self.panel_dirty = true;
        }
    }

    fn clear_data(&mut self, m: &Value) {
        let now = now_ms();
        let from = match m["range"].as_str().unwrap_or("hour") {
            "hour" => now.saturating_sub(3_600_000),
            "day" => now.saturating_sub(86_400_000),
            "week" => now.saturating_sub(7 * 86_400_000),
            _ => 0,
        };
        let mut kinds = 0;
        if m["history"].as_bool().unwrap_or(false) {
            self.history.clear_range(from, now);
            self.history.save(&self.paths.history(), self.settings.history_days);
            kinds |= wv2::DATA_HISTORY;
        }
        if m["cache"].as_bool().unwrap_or(false) {
            kinds |= wv2::DATA_CACHE;
        }
        if m["cookies"].as_bool().unwrap_or(false) {
            kinds |= wv2::DATA_SITES;
        }
        if m["downloads"].as_bool().unwrap_or(false) {
            self.downloads.items.retain(|d| d.state == DlState::Progress || d.started < from);
            self.downloads.dirty = true;
        }
        self.hist_message = "Effacement en cours…".into();
        self.panel_dirty = true;
        if kinds == 0 {
            self.hist_message = "Données effacées.".into();
            return;
        }
        let p = self.proxy.clone();
        wv2::clear_data(&self.toolbar.webview(), kinds, from as f64 / 1000.0, now as f64 / 1000.0 + 60.0, move |ok| {
            let _ = p.send_event(Ev::ClearDone(if ok { "Données effacées.".into() } else { "L'effacement a échoué.".into() }));
        });
    }

    // -------------------------------------------------------------- Téléchargements

    fn on_download(&mut self, id: u64, msg: DlMsg) {
        let now = now_ms();
        match msg {
            DlMsg::Start { url, path, total, private, tab } => {
                let name = Path::new(&path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "fichier".into());
                self.downloads.items.push(Download {
                    id,
                    url,
                    path,
                    name,
                    total,
                    received: 0,
                    state: DlState::Progress,
                    private,
                    keep: false,
                    started: now,
                    finished: 0,
                    paused: false,
                    resumable: false,
                    speed: 0,
                });
                self.downloads.next_id = self.downloads.next_id.max(id + 1);
                self.dl_owner.insert(id, tab);
                // onglet de relance : il n'a plus rien à montrer, il se range jusqu'à la fin du téléchargement
                if self.dl_retry.remove(&tab) {
                    if let Some(i) = self.idx_of(tab) {
                        self.tabs[i].url.clear();
                        self.close_tab(i);
                    }
                }
                // ouvre le panneau pour montrer la progression
                if self.panel_kind != "downloads" {
                    self.toggle_panel("downloads");
                }
            }
            DlMsg::Progress { received, total } => {
                let at = Instant::now();
                if let Some(d) = self.downloads.get_mut(id) {
                    // vitesse lissée, mesurée sur au moins une seconde
                    let e = self.dl_rate.entry(id).or_insert((at, received));
                    let dt = at.duration_since(e.0).as_secs_f64();
                    if dt >= 1.0 {
                        let inst = received.saturating_sub(e.1) as f64 / dt;
                        d.speed = if d.speed == 0 { inst as u64 } else { (d.speed as f64 * 0.6 + inst * 0.4) as u64 };
                        *e = (at, received);
                    }
                    d.received = received;
                    if total > 0 {
                        d.total = total;
                    }
                    d.paused = false;
                }
                self.downloads.dirty = true;
                // quatre rafraîchissements par seconde au plus : la progression arrive par centaines
                if self.dl_refresh.elapsed() < Duration::from_millis(250) {
                    return;
                }
                self.dl_refresh = at;
            }
            DlMsg::State { state, path, why, resumable } => {
                let mut finished_ok = None;
                if let Some(d) = self.downloads.get_mut(id) {
                    if !path.is_empty() {
                        d.path = path.clone();
                        if let Some(n) = Path::new(&path).file_name() {
                            d.name = n.to_string_lossy().to_string();
                        }
                    }
                    match state {
                        2 => {
                            d.state = DlState::Done;
                            d.finished = now;
                            d.paused = false;
                            d.speed = 0;
                            if d.total == 0 {
                                d.total = d.received;
                            }
                            finished_ok = Some(d.name.clone());
                        }
                        1 if why == 2 => {
                            // mis en pause : rien n'est perdu
                            d.paused = true;
                            d.speed = 0;
                        }
                        1 if why == 1 => {
                            d.state = DlState::Cancelled;
                            d.finished = now;
                            d.paused = false;
                            d.speed = 0;
                        }
                        1 => {
                            // coupé par le réseau ou le serveur : reprenable si possible, sinon à relancer
                            d.state = DlState::Failed;
                            d.resumable = resumable;
                            d.finished = now;
                            d.paused = false;
                            d.speed = 0;
                        }
                        _ => {
                            // reprise après une pause ou une coupure
                            d.state = DlState::Progress;
                            d.paused = false;
                            d.resumable = false;
                            self.dl_rate.remove(&id);
                        }
                    }
                }
                let over = state == 2 || (state == 1 && why == 1) || (state == 1 && why == 3 && !resumable);
                if over {
                    self.shared.dl_ops.borrow_mut().remove(&id);
                    self.dl_rate.remove(&id);
                }
                if let Some(name) = finished_ok {
                    // panneau fermé : un avis propose d'ouvrir le fichier
                    if !(self.panel.is_some() && self.panel_kind == "downloads") {
                        self.dl_notice = Some((format!("Téléchargement terminé : {name}"), id));
                        self.layout();
                    }
                }
                self.release_parked();
            }
        }
        self.update_awake();
        self.downloads.dirty = true;
        self.ui_dirty = true;
        if self.panel_kind == "downloads" {
            self.panel_dirty = true;
        }
    }

    /// Onglets (ouverts ou fermés) qui ont encore un téléchargement en cours.
    fn downloading_tabs(&self) -> std::collections::HashSet<u32> {
        self.downloads
            .items
            .iter()
            .filter(|d| d.state == DlState::Progress)
            .filter_map(|d| self.dl_owner.get(&d.id).copied())
            .collect()
    }

    /// Remplace la page d'un onglet : si elle télécharge encore, on la garde cachée jusqu'à la fin.
    fn retire_wv(&mut self, i: usize, wv: Option<WebView>) {
        let Some(wv) = wv else { return };
        let id = self.tabs.get(i).map(|t| t.id).unwrap_or(0);
        if self.downloading_tabs().contains(&id) {
            let _ = wv.set_visible(false);
            self.parked.push((id, wv));
        }
    }

    /// Un onglet fermé pendant un téléchargement disparaît pour de bon quand ses téléchargements sont finis.
    fn release_parked(&mut self) {
        if self.parked.is_empty() {
            return;
        }
        let busy = self.downloading_tabs();
        self.parked.retain(|(tab, _)| busy.contains(tab));
    }

    /// Le PC ne se met pas en veille tout seul tant qu'un téléchargement avance.
    fn update_awake(&mut self) {
        let want = self.downloads.items.iter().any(|d| d.state == DlState::Progress && !d.paused);
        if want != self.awake {
            self.awake = want;
            sys::keep_awake(want);
        }
    }

    /// Relance un téléchargement depuis son adresse, dans un onglet en arrière-plan qui se ferme
    /// tout seul une fois le fichier pris en charge.
    fn download_again(&mut self, url: &str) {
        if !url.starts_with("http") {
            return;
        }
        let private = self.tabs.get(self.active).map(|t| t.private).unwrap_or(false);
        let id = self.next_id;
        self.open_tab(url, private, false, true);
        self.dl_retry.insert(id);
    }

    fn clean_downloads(&mut self, days: u32) {
        let recycle = self.settings.use_recycle_bin;
        for id in self.downloads.cleanable(days, now_ms()) {
            if let Some(d) = self.downloads.get_mut(id) {
                if sys::delete_file(Path::new(&d.path), recycle && !d.private) {
                    d.state = DlState::Deleted;
                }
            }
        }
        self.downloads.dirty = true;
        self.panel_dirty = self.panel_kind == "downloads";
    }

    fn auto_clean_downloads(&mut self) {
        self.last_autoclean = Instant::now();
        let days = self.settings.downloads_clean_days;
        if days > 0 {
            self.clean_downloads(days);
        }
    }

    // -------------------------------------------------------------- Maintenance

    // -------------------------------------------------------------- Vols (page intégrée)

    /// Message de la page « Vols ». Accepté seulement si l'onglet affiche bien la page
    /// intégrée (document sans adresse web) et si le jeton de session est le bon.
    /// Démarre les fils de traduction (images et textes) au premier besoin.
    fn ensure_workers(&mut self) {
        if self.scans_tx.is_some() {
            return;
        }
        let p = self.proxy.clone();
        let paths = self.paths.clone();
        self.scans_tx = Some(ocr::start(
            self.scans_mem.clone(),
            self.paths.data.join("scans-cache"),
            self.scans_images.clone(),
            self.tr_mode.clone(),
            move |tab, json| {
                let _ = p.send_event(Ev::ScanDone(tab, json));
            },
            move |line| debug_log(&paths, &line),
        ));
    }

    /// Sous-titres et textes des lecteurs vidéo (script présent dans tous les cadres, relayé par la page).
    fn on_tr(&mut self, id: u32, m: Value) {
        // sous-titres : seulement si la traduction des sous-titres est activée
        if m["n"].as_str() != Some(self.tr_nonce.as_str()) || self.idx_of(id).is_none() || !self.settings.subs_fr {
            return;
        }
        let rid = m["id"].as_u64().unwrap_or(0);
        let cost: usize = match m["op"].as_str() {
            Some("file") => m["text"].as_str().map(|t| t.len() / 2).unwrap_or(0),
            _ => m["texts"].as_array().map(|a| a.iter().map(|x| x.as_str().map(|t| t.chars().count().min(3000)).unwrap_or(0)).sum()).unwrap_or(0),
        };
        if !self.allow_work(id, cost, 0) {
            return self.scans_post(id, &json!({"rng": "tr", "id": rid, "ok": false, "error": "trop de texte demandé d'un coup"}).to_string());
        }
        let work = match m["op"].as_str().unwrap_or("") {
            "texts" => ocr::TextWork::Texts { texts: clean_texts(&m["texts"]), spoken: m["spoken"].as_bool().unwrap_or(true) },
            "file" => {
                let t = m["text"].as_str().unwrap_or("");
                if t.len() > 3_000_000 {
                    return self.scans_post(id, &json!({"rng": "tr", "id": rid, "ok": false, "error": "fichier trop grand"}).to_string());
                }
                ocr::TextWork::File(t.to_string())
            }
            _ => return,
        };
        self.ensure_workers();
        if let Some(w) = &self.scans_tx {
            let _ = w.text.send(ocr::TextJob { tab: id, rid, channel: "tr", work });
        }
    }

    fn on_vols(&mut self, id: u32, source: &str, msg: &str) {
        if msg.starts_with("{\"rng\":\"tr\"") {
            if let Ok(m) = serde_json::from_str::<Value>(msg) {
                self.on_tr(id, m);
            }
            return;
        }
        if msg.starts_with("{\"rng\":\"scans\"") {
            if let Ok(m) = serde_json::from_str::<Value>(msg) {
                self.on_scans(id, source, m);
            }
            return;
        }
        let Some(i) = self.idx_of(id) else { return };
        if self.tabs[i].url != VOLS || !(source.is_empty() || source.starts_with("about:") || source.starts_with("data:")) {
            return;
        }
        let Ok(m) = serde_json::from_str::<Value>(msg) else { return };
        if m["n"].as_str() != Some(self.vols_nonce.as_str()) {
            return;
        }
        let rid = m["id"].as_u64().unwrap_or(0);
        let reply = |ok: bool, extra: Value| {
            let mut r = json!({"id": rid, "ok": ok});
            if let (Some(r), Some(e)) = (r.as_object_mut(), extra.as_object()) {
                r.extend(e.clone());
            }
            r.to_string()
        };
        match m["op"].as_str().unwrap_or("") {
            "config" => self.vols_post(id, &reply(true, json!({"config": self.vols.public()}))),
            "setToken" => {
                let token = m["token"].as_str().unwrap_or("").trim().to_string();
                let marker = m["marker"].as_str().unwrap_or("").trim().to_string();
                if !rustngo::flights::valid_token(&token) {
                    let e = "Cette clé n'a pas le bon format : une suite de lettres et de chiffres (32 en général), copiée depuis Travelpayouts.";
                    return self.vols_post(id, &reply(false, json!({"error": e})));
                }
                if !rustngo::flights::valid_marker(&marker) {
                    return self.vols_post(id, &reply(false, json!({"error": "L'identifiant partenaire ne contient que des chiffres."})));
                }
                let p = self.proxy.clone();
                std::thread::spawn(move || {
                    let res = match sys::http_get(&rustngo::flights::token_check_url(), &[("X-Access-Token", &token)]) {
                        Ok((401 | 403, _)) => Err("refusée".to_string()),
                        Ok(_) => Ok(()),
                        Err(e) => Err(e),
                    };
                    let _ = p.send_event(Ev::VolsToken(id, rid, token, marker, res));
                });
            }
            "forgetToken" => {
                self.vols.token.clear();
                self.save_vols();
                self.vols_post(id, &reply(true, json!({"config": self.vols.public()})));
            }
            "api" => {
                if self.vols.token.is_empty() {
                    return self.vols_post(id, &reply(false, json!({"error": "notoken"})));
                }
                let url = match rustngo::flights::api_url(m["path"].as_str().unwrap_or(""), &m["params"]) {
                    Ok(u) => u,
                    Err(e) => return self.vols_post(id, &reply(false, json!({"error": e}))),
                };
                let (p, token) = (self.proxy.clone(), self.vols.token.clone());
                std::thread::spawn(move || {
                    let r = match sys::http_get(&url, &[("X-Access-Token", &token)]) {
                        Ok((status, body)) => json!({"id": rid, "ok": status == 200, "status": status, "body": body}),
                        Err(e) => json!({"id": rid, "ok": false, "status": 0, "error": e}),
                    };
                    let _ = p.send_event(Ev::VolsReply(id, r.to_string()));
                });
            }
            "saveAlerts" => {
                self.vols.alerts = rustngo::flights::sanitize_alerts(&m["alerts"]);
                self.save_vols();
                self.vols_post(id, &reply(true, json!({"config": self.vols.public()})));
            }
            "checkAlerts" => {
                if self.vols_checking || self.vols.alerts.is_empty() || self.vols.token.is_empty() {
                    return self.vols_post(id, &reply(true, json!({"config": self.vols.public(), "messages": []})));
                }
                self.start_vols_check(Some((id, rid)));
            }
            "open" => {
                let url = m["url"].as_str().unwrap_or("");
                if rustngo::flights::safe_open_url(url) {
                    let private = self.tabs[i].private;
                    self.open_tab(url, private, true, true);
                }
            }
            _ => {}
        }
    }

    // -------------------------------------------------------------- traduction des scans

    /// Message du script de traduction des scans. Accepté seulement si la traduction est active
    /// dans cet onglet et si le jeton de session est le bon.
    fn on_scans(&mut self, id: u32, source: &str, m: Value) {
        let Some(i) = self.idx_of(id) else { return };
        if !self.tabs[i].ts.scans_on.get() || m["n"].as_str() != Some(self.scans_nonce.as_str()) {
            return;
        }
        let rid = m["id"].as_u64().unwrap_or(0);
        let series: String = m["series"].as_str().unwrap_or("").chars().take(200).collect();
        let reply = |extra: Value| {
            let mut r = json!({"rng": "scans", "id": rid, "ok": true});
            if let (Some(r), Some(e)) = (r.as_object_mut(), extra.as_object()) {
                r.extend(e.clone());
            }
            r.to_string()
        };
        match m["op"].as_str().unwrap_or("") {
            "img" => {
                let url: String = m["url"].as_str().unwrap_or("").chars().take(4096).collect();
                let data = m["data"].as_str().and_then(rustngo::scans::b64);
                if data.is_none() && !ocr::public_url(&url) {
                    return self.scans_post(id, &reply(json!({"ok": false, "error": "adresse d'image refusée"})));
                }
                let referer = if source.starts_with("http") { source.to_string() } else { self.tabs[i].ts.top.borrow().clone() };
                let zone = m["zone"].as_array().filter(|a| a.len() == 4).map(|a| {
                    let g = |k: usize| a[k].as_f64().unwrap_or(0.0).clamp(0.0, 100_000.0) as f32;
                    [g(0), g(1), g(2), g(3)]
                });
                // la question « déjà traduite ? » ne compte pas, l'image à lire oui
                if !self.allow_work(id, 0, if m["ask"].as_bool() == Some(true) { 0 } else { 1 }) {
                    return self.scans_post(id, &reply(json!({"ok": false, "error": "trop d'images demandées d'un coup : nouvel essai dans un moment"})));
                }
                let private = self.tabs[i].private;
                let ask = m["ask"].as_bool().unwrap_or(false);
                let job = ocr::Job { tab: id, rid, url, referer, data, lang: m["lang"].as_str().and_then(rustngo::scans::Lang::from_code), series, zone, private, ask };
                self.ensure_workers();
                if let Some(w) = &self.scans_tx {
                    let _ = w.img.send(job);
                }
            }
            "texts" => {
                // texte de la page (barre 文A)
                let texts = clean_texts(&m["texts"]);
                if !self.allow_work(id, texts.iter().map(|t| t.chars().count()).sum(), 0) {
                    return self.scans_post(id, &reply(json!({"ok": false, "error": "trop de texte demandé d'un coup"})));
                }
                self.ensure_workers();
                if let Some(w) = &self.scans_tx {
                    let _ = w.text.send(ocr::TextJob { tab: id, rid, channel: "scans", work: ocr::TextWork::Texts { texts, spoken: false } });
                }
            }
            "subs" => {
                let on = m["on"].as_bool().unwrap_or(true);
                self.settings.subs_fr = on;
                let _ = save_json(&self.paths.settings(), &self.settings);
                if let Some(wv) = &self.tabs[i].wv {
                    wv2::exec_quiet(&wv.webview(), &format!("window.__rngTr&&window.__rngTr.setSubs({on})"));
                }
                self.scans_post(id, &reply(json!({})));
            }
            "progress" => {
                // où en est la lecture (jamais en navigation privée)
                if !self.tabs[i].private {
                    let title = m["title"].as_str().unwrap_or("");
                    let url = m["url"].as_str().unwrap_or("");
                    let frac = m["frac"].as_f64().unwrap_or(0.0) as f32;
                    self.reading.update(&series, title, url, frac);
                    let _ = save_json(&self.paths.reading(), &self.reading);
                }
                self.scans_post(id, &reply(json!({"ok": true})));
            }
            "check" => {
                let langs: Vec<&str> = ocr::available().iter().map(|l| l.code()).collect();
                let etude = self.scans_mem.lock().map(|m| !m.etude_off).unwrap_or(false);
                self.scans_post(id, &reply(json!({"available": langs, "etude": etude, "subs": self.settings.subs_fr})));
            }
            "install" => {
                // une demande à Windows toutes les deux minutes au plus (une page ne peut pas en enchaîner)
                if self.last_install.map(|t| t.elapsed() < Duration::from_secs(120)).unwrap_or(false) {
                    return self.scans_post(id, &reply(json!({"started": false})));
                }
                self.last_install = Some(Instant::now());
                let want: Vec<rustngo::scans::Lang> = m["langs"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().and_then(rustngo::scans::Lang::from_code)).collect()).unwrap_or_default();
                let have = ocr::available();
                let missing: Vec<rustngo::scans::Lang> = want.into_iter().filter(|l| !have.contains(l)).collect();
                let started = ocr::install(&missing);
                debug_log(&self.paths, &format!("scans : installation de la lecture demandée ({}) → {}", missing.iter().map(|l| l.code()).collect::<Vec<_>>().join(", "), if started { "lancée" } else { "refusée ou impossible" }));
                self.scans_post(id, &reply(json!({"started": started})));
            }
            "correct" => {
                let src: String = m["src"].as_str().unwrap_or("").chars().take(600).collect();
                let before: String = m["before"].as_str().unwrap_or("").chars().take(600).collect();
                let after: String = m["fr"].as_str().unwrap_or("").chars().take(600).collect();
                let (src, before) = (src.as_str(), before.as_str());
                if !src.is_empty() && !after.trim().is_empty() && !series.is_empty() {
                    if let Ok(mut mem) = self.scans_mem.lock() {
                        mem.correct(&series, src, before, &after);
                        let _ = save_json(&self.paths.scans(), &*mem);
                    }
                }
                self.scans_post(id, &reply(json!({})));
            }
            "vous" => {
                let known = self.scans_mem.lock().map(|m| m.series.contains_key(&series) || m.series.len() < 400).unwrap_or(false);
                if !series.is_empty() && known {
                    if let Ok(mut mem) = self.scans_mem.lock() {
                        mem.series.entry(series.clone()).or_default().vous = m["on"].as_bool().unwrap_or(false);
                        let _ = save_json(&self.paths.scans(), &*mem);
                    }
                }
                self.scans_post(id, &reply(json!({})));
            }
            "etude" => {
                if let Ok(mut mem) = self.scans_mem.lock() {
                    mem.etude_off = !m["on"].as_bool().unwrap_or(true);
                    let _ = save_json(&self.paths.scans(), &*mem);
                }
                self.scans_post(id, &reply(json!({})));
            }
            "off" => {
                self.tabs[i].ts.scans_on.set(false);
                self.ui_dirty = true;
                self.sync_image_hook(i);
            }
            _ => {}
        }
    }

    /// Écoute des images reçues par la page, pour la traduction des scans.
    fn image_hook(&self, core: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2, ts: &Rc<TabShared>) -> Option<i64> {
        let cache = self.scans_images.clone();
        let ts = ts.clone();
        wv2::on_image_response(core, move || ts.scans_on.get(), move |url, bytes| {
            if let Ok(mut c) = cache.lock() {
                c.put(url, bytes);
            }
        })
    }

    /// Branche ou débranche l'écoute des images selon l'état de la traduction dans l'onglet.
    fn sync_image_hook(&self, i: usize) {
        let Some(t) = self.tabs.get(i) else { return };
        let Some(wv) = &t.wv else { return };
        let core = wv.webview();
        match (t.ts.scans_on.get(), t.ts.img_token.get()) {
            (true, None) => t.ts.img_token.set(self.image_hook(&core, &t.ts)),
            (false, Some(tok)) => {
                wv2::off_image_response(&core, tok);
                t.ts.img_token.set(None);
            }
            _ => {}
        }
        if !self.tabs.iter().any(|t| t.ts.scans_on.get()) {
            if let Ok(mut c) = self.scans_images.lock() {
                c.clear();
            }
        }
    }

    /// Quota par onglet et par minute : 500 000 caractères à traduire et 300 images. Largement
    /// au-dessus d'une lecture normale (un chapitre entier, un épisode sous-titré), mais une page
    /// ne peut pas s'en servir pour faire travailler le PC ou épuiser l'accès à Google.
    fn allow_work(&mut self, id: u32, chars: usize, images: usize) -> bool {
        let now = Instant::now();
        let e = self.work_budget.entry(id).or_insert((now, 0, 0));
        if now.duration_since(e.0) > Duration::from_secs(60) {
            *e = (now, 0, 0);
        }
        if e.1 + chars > 500_000 || e.2 + images > 300 {
            return false;
        }
        e.1 += chars;
        e.2 += images;
        true
    }

    fn scans_post(&self, id: u32, json: &str) {
        if let Some(t) = self.idx_of(id).and_then(|i| self.tabs.get(i)) {
            if let Some(wv) = &t.wv {
                wv2::post_string(&wv.webview(), json);
            }
        }
    }

    /// Nouvelle version déposée pendant que RustNgo est ouvert : un avis propose de redémarrer
    /// (jamais d'office : un téléchargement ou un formulaire en cours ne doit pas être coupé).
    fn check_ready_update(&mut self, now: bool) {
        if !now && self.update_checked.elapsed() < Duration::from_secs(120) {
            return;
        }
        self.update_checked = Instant::now();
        let Some(v) = sys::ready_update() else { return };
        let text = format!("La version {v} de RustNgo est prête. Redémarrer pour l'utiliser ? Tes onglets seront rouverts.");
        if self.restart_notice.as_deref() != Some(text.as_str()) && self.restart_dismissed.as_deref() != Some(text.as_str()) {
            self.restart_notice = Some(text);
            self.layout();
            self.ui_dirty = true;
        }
    }

    /// Enregistre vols.json avec la clé chiffrée (DPAPI) ; en clair seulement si le chiffrement échoue.
    fn save_vols(&self) {
        let mut v = self.vols.clone();
        if let Some(p) = sys::protect(&v.token) {
            v.token_protected = p;
            v.token.clear();
        } else {
            v.token_protected.clear();
        }
        let _ = save_json(&self.paths.vols(), &v);
    }

    /// Envoie une réponse à l'onglet « Vols » (s'il l'affiche toujours).
    fn vols_post(&self, id: u32, json: &str) {
        if let Some(t) = self.idx_of(id).and_then(|i| self.tabs.get(i)) {
            if t.url == VOLS {
                if let Some(wv) = &t.wv {
                    wv2::post_string(&wv.webview(), json);
                }
            }
        }
    }

    /// Vérifie les alertes de prix en arrière-plan (toutes les 6 heures, ou à la demande).
    fn start_vols_check(&mut self, reply: Option<(u32, u64)>) {
        let reqs = rustngo::flights::alert_requests(&self.vols.alerts);
        if reqs.is_empty() || self.vols.token.is_empty() {
            return;
        }
        self.vols_checking = true;
        let (p, token) = (self.proxy.clone(), self.vols.token.clone());
        std::thread::spawn(move || {
            let results: Vec<(String, Option<String>)> = reqs
                .into_iter()
                .map(|(aid, url)| {
                    let body = match sys::http_get(&url, &[("X-Access-Token", &token)]) {
                        Ok((200, b)) => Some(b),
                        _ => None,
                    };
                    (aid, body)
                })
                .collect();
            let _ = p.send_event(Ev::VolsChecked(reply, results));
        });
    }

    /// Note les processus WebView2 principaux de RustNgo : au prochain démarrage, on attend
    /// qu'ils soient fermés pour ne pas s'y raccrocher (voir `sys::wait_previous_webviews`).
    fn record_webview_pids(&mut self) {
        let mut pids: Vec<u32> = std::iter::once(&self.toolbar)
            .chain(self.panel.iter())
            .chain(self.suggest.iter())
            .chain(self.tabs.iter().filter_map(|t| t.wv.as_ref()))
            .chain(self.parked.iter().map(|(_, w)| w))
            .map(|w| wv2::browser_pid(&w.webview()))
            .filter(|&p| p != 0)
            .collect();
        pids.sort_unstable();
        pids.dedup();
        if pids != self.wv_pids {
            let text: String = pids.iter().map(|p| format!("{p}\n")).collect();
            let _ = std::fs::write(self.paths.data.join("webview2.pids"), text);
            self.wv_pids = pids;
        }
    }

    fn maintenance(&mut self) {
        self.record_webview_pids();
        let suspend = Duration::from_secs(self.settings.suspend_after_min as u64 * 60);
        let discard = Duration::from_secs(self.settings.discard_after_min as u64 * 60);
        let active = self.active;
        let mut changed = false;
        let busy = self.downloading_tabs();
        for (i, t) in self.tabs.iter_mut().enumerate() {
            if i == active || t.wv.is_none() || t.audio {
                continue;
            }
            let idle = t.last_active.elapsed();
            // un onglet qui télécharge reste éveillé : sinon le téléchargement ne serait plus suivi
            if busy.contains(&t.id) {
                continue;
            }
            if self.settings.discard_after_min > 0 && idle >= discard && !t.private {
                // Libère toute la mémoire : l'onglet sera rechargé quand on y reviendra.
                t.wv = None;
                t.suspended = false;
                t.loading = false;
                changed = true;
            } else if self.settings.suspend_after_min > 0 && idle >= suspend && !t.suspended {
                if let Some(wv) = &t.wv {
                    wv2::try_suspend(&wv.webview());
                    t.suspended = true;
                    changed = true;
                }
            }
        }
        if changed {
            self.ui_dirty = true;
        }
        if self.last_save.elapsed() >= Duration::from_secs(60) {
            self.last_save = Instant::now();
            self.history.save(&self.paths.history(), self.settings.history_days);
            self.downloads.save(&self.paths.downloads());
            if self.session_dirty {
                self.save_session();
            }
        }
        if self.last_autoclean.elapsed() >= Duration::from_secs(6 * 3600) {
            self.auto_clean_downloads();
        }
        if !self.vols_checking && Instant::now() >= self.vols_after && self.vols.due(now_ms()) {
            self.start_vols_check(None);
        }
        if self.history.entries.len() > 100 && self.settings.history_days > 0 {
            self.history.prune(self.settings.history_days, now_ms());
        }
    }
}

/// Fait tourner la boucle de messages Windows jusqu'à une réponse (ou l'expiration du délai).
fn pump_until<T>(rx: &std::sync::mpsc::Receiver<T>, timeout: Duration) -> Option<T> {
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};
    let start = Instant::now();
    loop {
        if let Ok(v) = rx.try_recv() {
            return Some(v);
        }
        if start.elapsed() > timeout {
            return None;
        }
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[allow(dead_code)]
fn _unused(_: PathBuf) {}
