//! RustNgo : fenêtre, onglets, panneaux et branchement du bloqueur.

mod banc;
mod claude;
mod features;
mod proxy;
#[cfg(windows)]
mod default_browser;
#[cfg(target_os = "linux")]
#[path = "default_browser_linux.rs"]
mod default_browser;
mod local;
mod ocr;
mod phone;
mod speech;
#[cfg(windows)]
mod sys;
#[cfg(target_os = "linux")]
#[path = "sys_linux.rs"]
mod sys;
#[cfg(windows)]
mod systools;
#[cfg(target_os = "linux")]
#[path = "systools_linux.rs"]
mod systools;
// WebView2 sous Windows, WebKitGTK sous Linux : mêmes fonctions des deux côtés
#[cfg(windows)]
mod wv2;
#[cfg(target_os = "linux")]
#[path = "wk.rs"]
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
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Icon, Window, WindowBuilder};
#[cfg(windows)]
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
#[cfg(target_os = "linux")]
use wv2::Env as ICoreWebView2Environment;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};
#[cfg(windows)]
use wry::{WebViewBuilderExtWindows, WebViewExtWindows};
#[cfg(target_os = "linux")]
use wry::{WebViewBuilderExtUnix, WebViewExtUnix};

const TOOLBAR_HTML: &str = include_str!("../../ui/toolbar.html");
const PANEL_HTML: &str = include_str!("../../ui/panel.html");
const SUGGEST_HTML: &str = include_str!("../../ui/suggest.html");
const NEWTAB_HTML: &str = include_str!("../../ui/newtab.html");
const VOLS_HTML: &str = include_str!("../../ui/vols.html");
const NOUVEAUTES_HTML: &str = include_str!("../../ui/nouveautes.html");
const REGLAGES_HTML: &str = include_str!("../../ui/reglages.html");
const AIRPORTS_JSON: &str = include_str!("../../assets/airports.json");
use rustngo::security::SECURITY_JS;
const ICON_RGBA: &[u8] = include_bytes!("../../assets/icon64.rgba");
#[cfg(target_os = "linux")]
const ICON_PNG_256: &[u8] = include_bytes!("../../docs/icon-256.png");

// ------------------------------------------------------------------ Vues : Windows et Linux

/// Construit une vue rangée dans la fenêtre principale.
trait BuildChild {
    fn build_child(self, w: &Window) -> wry::Result<WebView>;
}

#[cfg(windows)]
impl BuildChild for WebViewBuilder<'_> {
    fn build_child(self, w: &Window) -> wry::Result<WebView> {
        self.build_as_child(w)
    }
}

#[cfg(windows)]
fn new_builder<'a>() -> WebViewBuilder<'a> {
    WebViewBuilder::new()
}

#[cfg(windows)]
trait UiProtocol {
    fn with_ui_protocol(self) -> Self;
}

#[cfg(windows)]
impl UiProtocol for WebViewBuilder<'_> {
    fn with_ui_protocol(self) -> Self {
        self.with_custom_protocol("rustngo".into(), serve_ui)
    }
}

#[cfg(target_os = "linux")]
thread_local! {
    // Zone GTK où sont posées toutes les vues (barre, panneau, onglets…).
    static AREA: RefCell<Option<gtk::Fixed>> = const { RefCell::new(None) };
    // Contexte web commun aux vues (cookies, cache, données des sites), créé une fois.
    static CTX: Cell<*mut WebContext> = const { Cell::new(std::ptr::null_mut()) };
    static CTX_DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

#[cfg(target_os = "linux")]
fn shared_ctx() -> &'static mut WebContext {
    let p = CTX.with(|c| {
        if c.get().is_null() {
            let dir = CTX_DIR.with(|d| d.borrow().clone());
            c.set(Box::into_raw(Box::new(WebContext::new(dir))));
        }
        c.get()
    });
    // un seul fil (celui de l'interface) et des constructions de vues l'une après l'autre
    unsafe { &mut *p }
}

#[cfg(target_os = "linux")]
fn new_builder<'a>() -> WebViewBuilder<'a> {
    WebViewBuilder::new_with_web_context(shared_ctx())
}

#[cfg(target_os = "linux")]
impl BuildChild for WebViewBuilder<'_> {
    fn build_child(self, _w: &Window) -> wry::Result<WebView> {
        let area = AREA.with(|a| a.borrow().clone()).ok_or(wry::Error::MessageSender)?;
        let wv = self.build_gtk(&area)?;
        wv2::prepare(&wv.webview());
        Ok(wv)
    }
}

/// Marque posée au démarrage (mode d'affichage essayé), retirée dès la première page affichée
/// ou à la fermeture normale : si elle est encore là au lancement suivant, ce mode a échoué.
const DISPLAY_MARK: &str = "affichage-essai.txt";

/// Linux : choisit et applique les réglages d'affichage de WebKitGTK (avant le démarrage de GTK).
/// Renvoie le mode utilisé pour ce lancement.
#[cfg(target_os = "linux")]
fn prepare_display(paths: &Paths, settings: &Settings) -> String {
    use rustngo::affichage;
    let mark = paths.data.join(DISPLAY_MARK);
    let last = std::fs::read_to_string(&mark).ok();
    let mode = affichage::effective(&settings.linux_display, last.as_deref());
    let (vars, why) = affichage::plan(&mode, sys::display_machine(), &|k| std::env::var_os(k).is_some());
    for (k, v) in &vars {
        // aucun autre fil n'est encore lancé : rien ne lit l'environnement en même temps
        std::env::set_var(k, v);
    }
    let set: Vec<String> = vars.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let mut line = format!("{why}{}", if set.is_empty() { String::new() } else { format!(" ({})", set.join(" ")) });
    if let Some(prev) = &last {
        line = format!("le lancement précédent (mode « {} ») s'est arrêté avant d'afficher une page ; {line}", prev.trim());
    }
    debug_log(paths, &line);
    let _ = std::fs::write(&mark, &mode);
    mode
}

/// Fonctions propres à WebView2 : sans effet sous Linux.
#[cfg(target_os = "linux")]
trait LinuxBuilder {
    fn with_environment(self, _env: ICoreWebView2Environment) -> Self;
    fn with_additional_browser_args(self, _a: String) -> Self;
    fn with_browser_accelerator_keys(self, _on: bool) -> Self;
    fn with_ui_protocol(self) -> Self;
}

#[cfg(target_os = "linux")]
impl LinuxBuilder for WebViewBuilder<'_> {
    fn with_environment(self, _env: ICoreWebView2Environment) -> Self {
        self
    }
    fn with_additional_browser_args(self, _a: String) -> Self {
        self
    }
    fn with_browser_accelerator_keys(self, _on: bool) -> Self {
        self
    }
    /// Le protocole rustngo:// est déclaré une fois sur le contexte commun.
    fn with_ui_protocol(self) -> Self {
        if shared_ctx().is_custom_protocol_registered("rustngo") {
            self
        } else {
            self.with_custom_protocol("rustngo".into(), serve_ui)
        }
    }
}

/// Linux : pas de poignée de fenêtre Windows ; les menus et boîtes de dialogue trouvent la
/// fenêtre principale eux-mêmes.
#[cfg(target_os = "linux")]
trait LinuxWindow {
    fn hwnd(&self) -> isize;
}

#[cfg(target_os = "linux")]
impl LinuxWindow for Window {
    fn hwnd(&self) -> isize {
        0
    }
}

/// Zone GTK qui peut rétrécir avec sa fenêtre (fenêtre de la vidéo flottante).
#[cfg(target_os = "linux")]
fn gtk_area(win: &Window) -> Option<gtk::Fixed> {
    use gtk::prelude::*;
    use tao::platform::unix::WindowExtUnix;
    let area = gtk::Fixed::new();
    let scroll = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
    scroll.set_policy(gtk::PolicyType::External, gtk::PolicyType::External);
    scroll.add(&area);
    win.default_vbox()?.pack_start(&scroll, true, true, 0);
    scroll.show_all();
    Some(area)
}

/// Linux : une vue passe au premier plan de la zone en y étant reposée (GtkFixed dessine ses
/// enfants dans l'ordre où ils ont été ajoutés).
#[cfg(target_os = "linux")]
fn raise_view(wv: &WebView, x: f64, y: f64) {
    use gtk::prelude::*;
    let w = wv.webview();
    if let Some(parent) = w.parent().and_then(|p| p.downcast::<gtk::Fixed>().ok()) {
        // déjà au premier plan : rien à faire (reposer la vue la ferait redessiner)
        if parent.children().last().map(|c| c == w.upcast_ref::<gtk::Widget>()).unwrap_or(false) {
            return;
        }
        let keep = w.clone();
        parent.remove(&keep);
        parent.put(&keep, x.round() as i32, y.round() as i32);
        keep.show();
    }
}

#[cfg(target_os = "linux")]
trait LinuxView {
    fn controller(&self) -> wv2::Ctl;
    fn environment(&self) -> ICoreWebView2Environment;
}

#[cfg(target_os = "linux")]
impl LinuxView for WebView {
    fn controller(&self) -> wv2::Ctl {
        self.webview()
    }
    fn environment(&self) -> ICoreWebView2Environment {
        wv2::Env
    }
}

const TAB_H: f64 = 36.0;
const BAR_H: f64 = 42.0;
const INFO_H: f64 = 44.0;
const PANEL_W: f64 = 400.0;
/// barre « Rechercher dans la page »
const FIND_H: f64 = 40.0;
/// barre de favoris, sous la barre d'adresse
const BM_H: f64 = 30.0;
/// barre d'onglets sur le côté
const SIDE_W: f64 = 240.0;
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
    /// extension téléchargée et décompressée (ou la raison de l'échec)
    ExtUnpacked(Result<rustngo::extensions::Installed, String>),
    /// réponse de WebView2 à l'installation
    ExtAdded(Result<(String, String), String>, rustngo::extensions::Installed),
    /// extensions vues par WebView2 au démarrage (identifiant, nom, active)
    ExtList(Vec<(String, String, bool)>),
    ExtBlur(String),
    /// le bouton d'une boutique a lancé le téléchargement d'un .crx (adresse, nom du fichier, onglet privé)
    ExtCrx(String, String, bool),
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
    VolsToken(u32, u64, String, String, String, Result<(), String>),
    /// alertes de prix vérifiées (page qui l'a demandé, résultats bruts par alerte)
    VolsChecked(Option<(u32, u64)>, Vec<(String, Option<String>)>),
    /// lecteur vidéo en iframe repéré : lui injecter ses propres règles (onglet, adresse du lecteur)
    FrameRules(u32, String),
    /// traduction d'une image de scan prête (onglet, JSON)
    ScanDone(u32, String),
    /// recherche dans la page : (onglet, n° du résultat affiché, nombre de résultats)
    FindRes(u32, i32, i32),
    /// zoom changé dans un onglet (Ctrl+molette, Ctrl+plus…)
    Zoom(u32, f64),
    /// texte d'une page chargée (onglet, JSON)
    PageText(u32, String),
    /// page d'une série suivie chargée dans la page cachée de vérification
    LibLoaded(String),
    /// liens relevés sur la page d'une série (série, JSON)
    LibLinks(String, Option<String>),
    /// mesures de la page entière pour la capture (onglet, JSON)
    ShotMetrics(u32, Option<String>),
    /// capture faite (onglet, JSON avec l'image en base64)
    Shot(u32, Option<String>),
    /// banc d'essai : sondage du chargement, relevé de la page, mesures du moteur, capture
    BancLoad(String),
    BancProbe(Option<String>),
    BancPerf(Option<String>),
    BancShot(Option<String>),
    BancFn(String, Option<String>),
    /// passages sponsorisés d'une vidéo (onglet, identifiant de la vidéo, passages en JSON)
    Sponsor(u32, String, String),
    /// vérification des mises à jour finie (demandée par l'utilisateur ?, version installée ou erreur)
    Updated(bool, Result<Option<String>, String>),
    /// liste des versions publiées
    Versions(Result<Vec<rustngo::update::Listed>, String>),
    /// version choisie téléchargée (étiquette, plus ancienne ?, résultat)
    VersionReady(String, bool, Result<String, String>),
    /// synchronisation avec le téléphone (association, échange)
    Phone(phone::PhoneEv),
    /// la voix de l'appareil a fini un paragraphe (onglet, n° du paragraphe, réussi ?)
    Said(u32, u64, bool),
    /// Linux : règles de blocage WebKit prêtes (identifiant, JSON, nombre de règles)
    #[cfg(target_os = "linux")]
    CbRules(String, String, usize),
}

// ------------------------------------------------------------------ État partagé avec les rappels COM

#[derive(Default)]
pub struct Shared {
    engine: RefCell<Option<Arc<Engine>>>,
    /// vrai quand le moteur des listes est là (au démarrage, seul le moteur des règles intégrées l'est)
    engine_full: Cell<bool>,
    popups: RefCell<HashSet<String>>,
    adblock: Cell<bool>,
    youtube: Cell<bool>,
    allow: RefCell<Vec<String>>,
    blocked_total: Cell<u64>,
    popups_blocked: Cell<u64>,
    /// statistiques du bloqueur (jour par jour, domaines)
    stats: RefCell<rustngo::stats::BlockStats>,
    dl_ops: RefCell<HashMap<u64, wv2::DlOp>>,
    dl_next: Cell<u64>,
    /// raccourcis clavier : « ctrl+shift+84 » → action
    keys: RefCell<HashMap<String, String>>,
    /// mode sombre des sites : réglage général, sites toujours / jamais assombris
    dark: RefCell<(String, Vec<String>, Vec<String>)>,
}

impl Shared {
    /// Le site est-il assombri ? (listes du site, puis réglage général ; « comme Windows » : thème de Windows)
    fn dark_for(&self, host: &str) -> bool {
        let d = self.dark.borrow();
        let on = |l: &Vec<String>| l.iter().any(|p| host_matches(host, p));
        if on(&d.2) {
            return false;
        }
        if on(&d.1) {
            return true;
        }
        match d.0.as_str() {
            "on" => true,
            "auto" => sys::windows_dark(),
            _ => false,
        }
    }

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
    /// numéro du script de page demandé en dernier : un ajout qui se termine après une nouvelle
    /// navigation (redirection youtube.com → www.youtube.com) est retiré au lieu de s'accumuler
    script_gen: Cell<u64>,
    /// page partie avant que le bloqueur soit prêt (démarrage) : rechargée quand il arrive,
    /// sinon elle n'aurait ni ses scriptlets ni ses règles de page (YouTube, anti-anti-bloqueurs)
    bare: Cell<bool>,
    /// taille des scriptlets injectés dans la page (journal : un site qui en manque se voit)
    scriptlet_bytes: Cell<usize>,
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
    /// épinglé : à gauche, réduit à son icône
    pinned: bool,
    group: Option<u32>,
    /// zoom appliqué (pour reconnaître les changements faits par l'utilisateur)
    zoom: f64,
    /// chapitre de scans affiché (détecté par la page)
    chapter: Option<rustngo::library::ChapterInfo>,
    /// mode lecture (plein écran, seulement les pages du chapitre) ou article mis en page
    reader: bool,
    /// la page affichée est un article (mode lecture possible)
    article: bool,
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
            pinned: false,
            group: None,
            zoom: 1.0,
            chapter: None,
            reader: false,
            article: false,
        }
    }
}

/// Avis simple dans la barre (boutons choisis), après les avis plus importants.
#[derive(Clone, Debug, Default)]
struct Notice {
    kind: String,
    text: String,
    allow: String,
    always: String,
    deny: String,
    good: bool,
    /// adresse ou donnée liée à l'avis (chapitre à lire, fichier…)
    data: String,
}

/// Actions différées (vérification des séries, sortie du mode lecture…).
#[derive(Clone, Debug, PartialEq)]
enum Timer {
    /// la page de la série est chargée : relever ses liens
    LibCollect(String),
    /// la page de la série ne répond pas
    LibTimeout(String),
    /// série suivante à vérifier
    LibNext,
    /// l'onglet n'est plus sur un chapitre : quitter le mode lecture
    ReaderOff(u32),
    /// capture d'une zone (onglet, paramètres de la capture)
    Capture(u32, String),
    /// banc d'essai : étape suivante
    Banc,
    /// une vraie page s'affiche depuis un moment : le mode d'affichage de ce lancement marche
    DisplayOk,
}

/// Vidéo flottante.
struct Pip {
    tab: u32,
    window: tao::window::Window,
}

/// Vérification d'une série dans une page cachée.
struct LibCheck {
    series: String,
    _wv: WebView,
}

/// Télécharge `RustNgo.exe` d'une version publiée, vérifie son empreinte et le prépare pour le
/// prochain démarrage (« RustNgo.new.exe ») ; `older` : version plus ancienne choisie exprès.
fn download_release(rel: &rustngo::update::Release, older: bool) -> Result<(), String> {
    use rustngo::update::*;
    let ua = format!("RustNgo/{}", env!("CARGO_PKG_VERSION"));
    let expected = match &rel.digest {
        Some(d) => d.clone(),
        None => {
            let url = rel.sha_url.as_ref().ok_or("empreinte de la version absente")?;
            let (_, b) = sys::http_get_public(url, &[("User-Agent", &ua)], 4096)?;
            sha_from_file(&String::from_utf8_lossy(&b)).ok_or("empreinte illisible")?
        }
    };
    let (c, exe) = sys::http_get_public(&rel.exe_url, &[("User-Agent", &ua)], 64 << 20)?;
    if c != 200 || !verify(&exe, &expected) {
        return Err("le fichier téléchargé ne correspond pas à l'empreinte publiée : ignoré".into());
    }
    let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())).ok_or("dossier de RustNgo introuvable")?;
    // Linux : RustNgo installé par un paquet .deb (dossier du système) — c'est le gestionnaire de paquets qui le met à jour
    #[cfg(target_os = "linux")]
    if std::fs::metadata(&dir).map(|m| m.permissions().readonly()).unwrap_or(true) || std::fs::File::create(dir.join(".rustngo-ecriture")).map(|_| std::fs::remove_file(dir.join(".rustngo-ecriture"))).is_err() {
        return Err("RustNgo a été installé avec le paquet .deb : télécharge le nouveau paquet sur GitHub (ou mets à jour avec ton gestionnaire de paquets).".into());
    }
    let part = dir.join(format!("{}.part", sys::NEW_EXE));
    std::fs::write(&part, &exe).map_err(|e| format!("écriture impossible ({e})"))?;
    std::fs::rename(&part, dir.join(sys::NEW_EXE)).map_err(|e| format!("écriture impossible ({e})"))?;
    let marker = dir.join("RustNgo.retour");
    if older {
        std::fs::write(&marker, &rel.tag).map_err(|e| format!("écriture impossible ({e})"))?;
    } else {
        let _ = std::fs::remove_file(&marker);
    }
    Ok(())
}

/// « 12 », « 12.5 »
fn fmt_num(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

fn group_color_name(c: &str) -> &'static str {
    GROUP_COLORS.iter().find(|(k, _)| *k == c).map(|(_, n)| *n).unwrap_or("Gris")
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(w.max(1.0), h.max(1.0)).into(),
    }
}

fn key_action(sh: &Shared, k: &wv2::Keys) -> Option<String> {
    sh.keys.borrow().get(&combo(k.ctrl, k.shift, k.alt, k.vk)).cloned()
}

/// Sert l'interface (barre et panneaux) via le protocole interne `rustngo://` (http://rustngo.localhost).
fn serve_ui(_id: wry::WebViewId, req: wry::http::Request<Vec<u8>>) -> wry::http::Response<std::borrow::Cow<'static, [u8]>> {
    // textes dans la langue choisie (traduits à l'affichage)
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
        Some(b) => builder.status(200).body(std::borrow::Cow::Owned(rustngo::i18n::page(b).into_bytes())),
        None => builder.status(404).body(std::borrow::Cow::Borrowed(&b""[..])),
    }
    .unwrap_or_else(|_| wry::http::Response::new(std::borrow::Cow::Borrowed(&b""[..])))
}

/// Les messages ne sont acceptés que s'ils viennent de l'interface de RustNgo.
fn ui_origin_ok(uri: &wry::http::Uri) -> bool {
    uri.host() == Some("rustngo.localhost") || uri.to_string().starts_with("rustngo://")
}

/// Date du jour (AAAA-MM-JJ, heure locale).
fn today() -> String {
    sys::local_stamp().get(..10).unwrap_or_default().to_string()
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
/// Tous les paramètres, dans un onglet (le bouton ⚙ ouvre seulement les réglages rapides sur le côté)
const REGLAGES: &str = "rustngo:parametres";

/// Pages intégrées à RustNgo (chargées en HTML, sans adresse web)
/// Raccourci de la barre des tâches (« --tache=vols ») : transmis comme « rustngo:tache:vols ».
const TASK: &str = "rustngo:tache:";

pub(crate) fn task_arg(a: &str) -> Option<String> {
    let t = a.trim().strip_prefix("--tache=")?;
    ["nouvel-onglet", "prive", "vols", "bibliotheque", "plus-tard"].contains(&t).then(|| format!("{TASK}{t}"))
}

/// Article gardé pour plus tard, lu hors ligne : « rustngo:plustard:<identifiant> »
const LATER: &str = "rustngo:plustard:";

fn is_internal(url: &str) -> bool {
    url == NEWTAB || url == VOLS || url == NOUVEAUTES || url == REGLAGES || url.starts_with(LATER)
}

const SCANS_JS: &str = include_str!("../../assets/scans.js");
const PERF_JS: &str = include_str!("../../assets/perf.js");
const TR_JS: &str = include_str!("../../assets/translate.js");
const PAGE_JS: &str = include_str!("../../assets/page.js");
const ARTICLE_JS: &str = include_str!("../../assets/article.js");
const READABILITY_JS: &str = include_str!("../../assets/readability.js");
/// Polices des bulles (licence SIL OFL, fabriquées par `tools/polices.py`) : famille, style, graisse, fichier.
const SCANS_FONTS: [(&str, &str, &str, &[u8]); 5] = [
    ("RNG Dialogue", "normal", "700", include_bytes!("../../assets/fonts/rng-dialogue.woff2")),
    ("RNG Texte", "normal", "400", include_bytes!("../../assets/fonts/rng-texte.woff2")),
    ("RNG Narration", "italic", "400", include_bytes!("../../assets/fonts/rng-narration.woff2")),
    ("RNG Pensee", "normal", "400", include_bytes!("../../assets/fonts/rng-pensee.woff2")),
    ("RNG Cri", "normal", "400", include_bytes!("../../assets/fonts/rng-cri.woff2")),
];
/// Police des bulles en chinois : envoyée seulement aux pages traduites vers le chinois.
const SCANS_FONT_ZH: &[u8] = include_bytes!("../../assets/fonts/rng-chinois.woff2");

fn scans_fonts_json() -> String {
    let list: Vec<Value> = SCANS_FONTS.iter().map(|(f, s, w, d)| json!({"f": f, "s": s, "w": w, "d": rustngo::util::b64_encode(d)})).collect();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".into())
}

/// Script de traduction des scans pour la page (polices et jeton de session compris).
/// Textes reçus d'une page : au plus 400, chacun limité.
fn clean_texts(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().take(400).map(|x| x.as_str().unwrap_or("").chars().take(3000).collect()).collect()).unwrap_or_default()
}

/// Script de traduction des sous-titres (tous les cadres de la page).
/// Messagerie des pages avec RustNgo : `window.chrome.webview` (WebView2) ou son équivalent Linux.
#[cfg(windows)]
fn bridge(s: String) -> String {
    s
}

#[cfg(target_os = "linux")]
fn bridge(s: String) -> String {
    wv2::bridge(&s)
}

fn tr_script(nonce: &str, subs: bool) -> String {
    let cfg = json!({"subs": subs, "tl": rustngo::i18n::current().google()});
    bridge(rustngo::i18n::localize_script(&TR_JS.replace("__TRNONCE__", nonce).replace("__TRCFG__", &cfg.to_string())))
}

fn scans_script(nonce: &str) -> String {
    // langue d'arrivée (peut différer de l'interface : le turc)
    let js = SCANS_JS.replace("'__LANG__'", &format!("'{}'", rustngo::scans::target().code()));
    bridge(rustngo::i18n::localize_script(&js.replace("__NONCE__", nonce).replace("\"__FONTS__\"", &scans_fonts_json())))
}

#[cfg(windows)]
fn bridge_html(s: String) -> String {
    s
}

#[cfg(target_os = "linux")]
fn bridge_html(s: String) -> String {
    wv2::bridge_html(&s)
}

fn reglages_html(nonce: &str) -> String {
    bridge_html(REGLAGES_HTML.replace("__NONCE__", nonce))
}

fn vols_html(nonce: &str) -> String {
    bridge_html(VOLS_HTML.replace("__NONCE__", nonce).replace("__AIRPORTS__", &AIRPORTS_JSON.replace("</", "<\\/")))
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
    /// groupes d'onglets
    groups: Vec<TabGroup>,
    next_group: u32,
    /// onglets dans une barre sur le côté (quand le réglage est actif)
    sidebar: Option<WebView>,
    /// bibliothèque de scans
    library: rustngo::library::Library,
    lib_check: Option<LibCheck>,
    lib_queue: std::collections::VecDeque<String>,
    lib_status: String,
    /// avis simple (nouveau chapitre, capture enregistrée…)
    notice: Option<Notice>,
    timers: Vec<(Instant, Timer)>,
    /// démarrage de RustNgo (rien de lourd dans la première minute)
    born: Instant,
    /// le plein écran vient du mode lecture (on le quitte en sortant du mode)
    reader_fs: bool,
    /// fermeture en cours (tout est enregistré)
    exiting: bool,
    /// Linux : mode d'affichage de ce lancement, en attente de la première page affichée
    display_trial: Option<String>,
    /// passages sponsorisés déjà demandés (vidéo → JSON)
    sb_cache: HashMap<String, String>,
    /// vidéo flottante : onglet et sa petite fenêtre toujours au premier plan
    pip: Option<Pip>,
    /// mises à jour depuis GitHub : vérification en cours, dernière vérification
    upd_busy: bool,
    upd_last: Option<Instant>,
    /// versions publiées sur GitHub (liste demandée dans les réglages)
    versions: Option<Result<Vec<rustngo::update::Listed>, String>>,
    versions_busy: bool,
    /// version choisie en cours de téléchargement
    installing: String,
    /// secteur débranché (mode économie « sur batterie »)
    on_battery: bool,
    pip_request: Option<u32>,
    /// barre « Rechercher dans la page » : ouverte, texte, (n° du résultat, nombre de résultats)
    find_open: bool,
    find_q: String,
    find_res: (i32, i32),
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
    /// synchronisation avec le téléphone
    phone: phone::Phone,
    /// articles gardés pour plus tard (liste ; le texte est dans un fichier par article)
    later: rustngo::later::Later,
    /// progression affichée sur le bouton de la barre des tâches
    taskbar_state: sys::Progress,
    /// voix de l'appareil (Linux) pour la lecture à voix haute
    speaker: speech::Speaker,
    tts_native: bool,
    diag_pages: u32,
    reload_on_engine: bool,
    own_env: bool,
    /// banc d'essai en cours (`--banc`)
    banc: Option<banc::Banc>,
    /// extensions chargées par le moteur (réglé au démarrage : toutes les vues doivent avoir le même)
    ext_env: bool,
    /// barre de favoris affichée lors du dernier envoi à la barre d'outils
    bm_shown: bool,
    /// favori à modifier dans le panneau des favoris
    bm_edit: Option<String>,
    /// extensions de Chrome et d'Edge installées (Windows)
    exts: Vec<rustngo::extensions::Installed>,
    /// installation en cours, dernier message pour le panneau
    ext_busy: bool,
    ext_msg: String,
    /// fenêtre d'une extension ouverte sous la barre (identifiant, vue)
    ext_popup: Option<(String, WebView)>,
    ext_blur: Option<(String, Instant)>,
    /// section à montrer à l'ouverture de la page « Paramètres »
    prefs_goto: String,
    #[cfg_attr(target_os = "linux", allow(dead_code))]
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
    /// jeton des messages du script d'aide des pages (gestes, texte pour l'historique…)
    page_nonce: String,
    /// texte des pages visitées (recherche dans l'historique par le contenu)
    page_index: Option<Arc<Mutex<rustngo::fulltext::PageIndex>>>,
    last_index_prune: Instant,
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
    let app_start = Instant::now();
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|a| a == "--elevated").unwrap_or(false) {
        std::process::exit(features::elevated_task(&args[2..]));
    }
    // banc d'essai : profil neuf à part, sans mise à jour ni lien avec un RustNgo déjà ouvert
    let banc_args = match banc::from_args(&args) {
        Some(Ok(b)) => Some(b),
        Some(Err(e)) => {
            eprintln!("banc : {e}");
            std::process::exit(2);
        }
        None => None,
    };
    if banc_args.is_none() && sys::apply_pending_update() {
        return;
    }
    // Linux : installation (installer.sh) — RustNgo s'ajoute au menu des applications
    #[cfg(target_os = "linux")]
    if args.iter().any(|a| a == "--register") {
        if let Ok(exe) = std::env::current_exe() {
            let ok = default_browser::register(&exe);
            println!("{}", if ok { "RustNgo est ajouté au menu des applications." } else { "Impossible d'ajouter RustNgo au menu des applications." });
        }
        return;
    }
    let targets = if banc_args.is_some() { Vec::new() } else { default_browser::cli_targets() };
    if banc_args.is_none() && !sys::single_instance() {
        // RustNgo est déjà ouvert : il ouvrira le lien dans un nouvel onglet
        default_browser::send_to_running(&targets);
        return;
    }
    let paths = match &banc_args {
        Some((_, out)) => {
            let p = banc::Banc::profile(out);
            Paths { config: p.join("config"), data: p.join("data") }
        }
        None => Paths {
            config: sys::env_dir("APPDATA", ".").join("RustNgo"),
            data: sys::env_dir("LOCALAPPDATA", ".").join("RustNgo"),
        },
    };
    let _ = std::fs::create_dir_all(&paths.config);
    let _ = std::fs::create_dir_all(&paths.data);
    // Linux : profil réservé au compte de l'utilisateur, contexte web rangé avec les données
    #[cfg(target_os = "linux")]
    {
        sys::make_private(&paths.config);
        sys::make_private(&paths.data);
        // un fichier que WebKit range lui-même (sans demander où) va dans le dossier courant
        let dl = sys::downloads_dir();
        let _ = std::fs::create_dir_all(&dl);
        let _ = std::env::set_current_dir(&dl);
        let dir = paths.webview();
        CTX_DIR.with(|d| *d.borrow_mut() = Some(dir));
    }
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
    let mut settings: Settings = load_json(&paths.settings());
    if banc_args.is_some() {
        // profil d'essai : pas de mise à jour, pas de session, pas d'annonce de nouveautés
        settings.auto_update = false;
        settings.restore_session = false;
        settings.seen_version = env!("CARGO_PKG_VERSION").to_string();
    }
    // Linux : réglages du rendu WebKitGTK, à fixer avant le démarrage de GTK et des processus de WebKit
    #[cfg(target_os = "linux")]
    let display_trial = if banc_args.is_none() { Some(prepare_display(&paths, &settings)) } else { None };
    #[cfg(not(target_os = "linux"))]
    let display_trial: Option<String> = None;
    let mut banc_run = banc_args.map(|(sites, out)| banc::Banc::new(sites, out, app_start));
    let ext_env = cfg!(windows) && settings.feature("extensions");
    // langue de l'interface (avant de construire la moindre page)
    rustngo::i18n::set(rustngo::i18n::resolve(&settings.language, &sys::system_lang()));
    rustngo::scans::set_target(&settings.scans_target);
    rustngo::i18n::set_debug(std::env::var_os("RUSTNGO_I18N_DEBUG").is_some());
    let settings_translator = settings.translator.clone();

    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    // sans barre de titre Windows : les onglets montent tout en haut, comme dans Chrome ;
    // l'ombre garde le cadre invisible qui permet de redimensionner la fenêtre par ses bords.
    // Sous Linux : barre de titre du bureau (déplacement et redimensionnement habituels).
    #[cfg(windows)]
    use tao::platform::windows::WindowBuilderExtWindows;
    #[cfg(windows)]
    let wb = WindowBuilder::new().with_decorations(false).with_undecorated_shadow(true);
    #[cfg(target_os = "linux")]
    let wb = WindowBuilder::new().with_decorations(true);
    let window = match wb
        .with_title("RustNgo")
        .with_inner_size(tao::dpi::LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(520.0, 360.0))
        .with_window_icon(Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64).ok())
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => {
            sys::error_box("RustNgo", &rustngo::i18n::trf("Impossible de créer la fenêtre : {}", &[&e]));
            return;
        }
    };

    // Linux : les vues sont posées dans une zone GTK qui peut rétrécir avec la fenêtre
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::*;
        use tao::platform::unix::WindowExtUnix;
        let area = gtk::Fixed::new();
        let scroll = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
        scroll.set_policy(gtk::PolicyType::External, gtk::PolicyType::External);
        scroll.add(&area);
        if let Some(vbox) = window.default_vbox() {
            vbox.pack_start(&scroll, true, true, 0);
        }
        scroll.show_all();
        sys::set_main(window.gtk_window().clone(), area.clone());
        AREA.with(|a| *a.borrow_mut() = Some(area));
    }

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
    #[cfg(target_os = "linux")]
    if let Some(port) = filt_port {
        filt.set_pac(String::new());
        wv2::set_proxy_port(port);
    }
    #[cfg(windows)]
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
    #[cfg(windows)]
    let tb = WebViewBuilder::new_with_web_context(&mut ctx);
    #[cfg(target_os = "linux")]
    let tb = {
        let _ = &mut ctx;
        new_builder()
    };
    // extensions de Chrome et d'Edge : à demander à la création de l'environnement (toutes les vues
    // qui partagent ce dossier de données doivent avoir le même réglage)
    #[cfg(windows)]
    let tb = {
        use wry::WebViewBuilderExtWindows;
        tb.with_browser_extensions_enabled(settings.feature("extensions"))
    };
    let toolbar = tb
        .with_additional_browser_args(args)
        .with_ui_protocol()
        .with_url("rustngo://localhost/toolbar.html")
        .with_bounds(rect(0.0, 0.0, width, TAB_H + BAR_H))
        .with_ipc_handler(move |req| {
            if ui_origin_ok(req.uri()) {
                let _ = p.send_event(Ev::Toolbar(req.into_body()));
            }
        })
        .with_browser_accelerator_keys(false)
        .build_child(&window);
    let toolbar = match toolbar {
        Ok(t) => t,
        Err(e) => {
            sys::error_box(
                "RustNgo",
                &rustngo::i18n::trf(
                    "Le moteur Microsoft Edge WebView2 n'a pas pu démarrer.\n\nInstalle « WebView2 Runtime » (gratuit) depuis :\nhttps://go.microsoft.com/fwlink/p/?LinkId=2124703\n\nDétail : {}",
                    &[&e],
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
    let library: rustngo::library::Library = load_json(&paths.library());
    let bookmarks = Bookmarks::load(&paths.bookmarks());
    let mut exts: Vec<rustngo::extensions::Installed> = load_json(&paths.extensions());
    // compatibilité recalculée à chaque démarrage (les règles s'affinent d'une version à l'autre)
    for e in exts.iter_mut() {
        e.compat = rustngo::extensions::compat_of(e);
    }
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
        groups: Vec::new(),
        next_group: 1,
        sidebar: None,
        library,
        lib_check: None,
        lib_queue: Default::default(),
        lib_status: String::new(),
        notice: None,
        timers: Vec::new(),
        born: Instant::now(),
        reader_fs: false,
        exiting: false,
        display_trial,
        sb_cache: HashMap::new(),
        pip: None,
        pip_request: None,
        upd_busy: false,
        upd_last: None,
        versions: None,
        versions_busy: false,
        installing: String::new(),
        on_battery: false,
        find_open: false,
        find_q: String::new(),
        find_res: (0, 0),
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
        phone: Default::default(),
        speaker: Default::default(),
        later: Default::default(),
        taskbar_state: sys::Progress::None,
        tts_native: speech::available(),
        diag_pages: 0,
        reload_on_engine: false,
        own_env: false,
        banc: banc_run.take(),
        ext_env,
        bm_shown: false,
        bm_edit: None,
        exts,
        ext_busy: false,
        ext_msg: String::new(),
        ext_popup: None,
        ext_blur: None,
        prefs_goto: String::new(),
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
        page_nonce: sys::random_token(),
        page_index: None,
        last_index_prune: Instant::now(),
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
    if app.banc.is_some() {
        app.banc_start();
    }
    // extensions : ce que WebView2 a gardé dans le profil (les autres sont reposées)
    if app.ext_env && !app.exts.is_empty() {
        let p = app.proxy.clone();
        wv2::ext_list(&app.toolbar.webview(), move |l| {
            let _ = p.send_event(Ev::ExtList(l));
        });
    }

    event_loop.run(move |event, target, control_flow| {
        app.handle(event, target, control_flow);
    });
}

impl App {
    // -------------------------------------------------------------- Démarrage / arrêt

    fn start(&mut self) {
        *self.shared.keys.borrow_mut() = shortcut_table(&self.settings.shortcuts);
        self.sync_dark();
        self.sync_page_index();
        if self.settings.dark_mode == "on" {
            wv2::set_color_scheme(&self.toolbar.webview(), "dark");
        }
        self.start_filters(false);
        self.claude_sync();
        self.phone_init();
        *self.shared.stats.borrow_mut() = load_json(&self.paths.config.join("stats-bloqueur.json"));
        self.later = load_json(&self.later_dir().join("liste.json"));
        self.auto_clean_downloads();
        let session: Session = load_json(&self.paths.session());
        // fichiers abîmés réparés au chargement (réglages, favoris, historique…) : on le dit
        let repairs = rustngo::store::take_repairs();
        for r in &repairs {
            debug_log(&self.paths, &format!("fichier réparé : {r}"));
        }
        if let Some(first) = repairs.first() {
            let text = if repairs.len() > 1 { rustngo::i18n::trf("{} (et {} autre(s) fichier(s) : détails dans debug.log)", &[first, &(repairs.len() - 1).to_string()]) } else { first.clone() };
            self.info("repair", &text);
        }
        // banc d'essai : ni liens reçus du système, ni inscription comme navigateur (un vrai RustNgo peut être ouvert)
        let urls = if self.banc.is_some() { Vec::new() } else { default_browser::cli_targets() };
        if self.banc.is_none() {
            default_browser::start_server(self.proxy.clone());
            if let Ok(exe) = std::env::current_exe() {
                default_browser::refresh(&exe);
            }
        }
        if self.downloads.items.is_empty() && self.history.entries.is_empty() {
            debug_log(&self.paths, "premier lancement");
        }
        if self.settings.restore_session && !session.tabs.is_empty() {
            self.groups = session.groups.clone();
            self.next_group = self.groups.iter().map(|g| g.id + 1).max().unwrap_or(1);
            for t in &session.tabs {
                let id = self.alloc_id();
                let mut tab = Tab::new(id, &t.url, &t.title, false);
                tab.pinned = t.pinned;
                tab.group = t.group.filter(|g| self.groups.iter().any(|x| x.id == *g));
                self.tabs.push(tab);
            }
            self.active = session.active.min(self.tabs.len() - 1);
            self.normalize_tabs();
        }
        let (tasks, urls): (Vec<String>, Vec<String>) = urls.into_iter().partition(|u| u.starts_with(TASK));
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
        self.sync_sidebar();
        let a = self.active;
        self.show_tab(a);
        self.layout();
        for t in &tasks {
            self.run_task(t);
        }
        #[cfg(windows)]
        if self.banc.is_some() {
            // banc d'essai : on ne touche pas aux raccourcis de la barre des tâches de l'utilisateur
        } else if let Err(e) = sys::set_jump_list(self.settings.feature("vols"), self.settings.feature("library")) {
            debug_log(&self.paths, &format!("liste de raccourcis de la barre des tâches : {e}"));
        }
    }

    /// Raccourci choisi dans la barre des tâches (clic droit sur RustNgo).
    fn run_task(&mut self, t: &str) {
        match t.strip_prefix(TASK).unwrap_or("") {
            "nouvel-onglet" => {
                self.open_tab(NEWTAB, false, true, false);
                self.focus_address();
            }
            "prive" => {
                self.open_tab(NEWTAB, true, true, false);
                self.focus_address();
            }
            "vols" => self.action("vols"),
            "bibliotheque" if self.panel_kind != "library" => self.toggle_panel("library"),
            "plus-tard" if self.panel_kind != "bookmarks" => self.toggle_panel("bookmarks"),
            _ => {}
        }
    }

    /// Progression des téléchargements sur le bouton de RustNgo dans la barre des tâches.
    fn taskbar_downloads(&mut self) {
        #[cfg(windows)]
        use tao::platform::windows::WindowExtWindows;
        let active: Vec<&Download> = self.downloads.items.iter().filter(|d| d.state == DlState::Progress).collect();
        let p = if active.is_empty() {
            sys::Progress::None
        } else if active.iter().any(|d| d.total == 0) {
            sys::Progress::Indeterminate
        } else {
            let done: u64 = active.iter().map(|d| d.received.min(d.total)).sum();
            let total: u64 = active.iter().map(|d| d.total).sum();
            if active.iter().all(|d| d.paused) {
                sys::Progress::Paused(done, total)
            } else {
                sys::Progress::Normal(done, total)
            }
        };
        if p != self.taskbar_state {
            self.taskbar_state = p;
            sys::taskbar_progress(self.window.hwnd(), p);
        }
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn later_dir(&self) -> PathBuf {
        self.paths.data.join("plus-tard")
    }

    fn save_later(&self) {
        let _ = save_json(&self.later_dir().join("liste.json"), &self.later);
    }

    /// Page de lecture hors ligne d'un article gardé.
    fn later_html(&self, id: &str) -> String {
        match rustngo::later::Later::get(&self.later_dir(), id) {
            Some(a) => {
                let d = rustngo::stats::day_string((a.ts / 86_400_000) as i64);
                rustngo::later::render_html(&a, &format!("{}/{}/{}", &d[8..10], &d[5..7], &d[0..4]))
            }
            None => format!("<!doctype html><meta charset=utf-8><p style=\"font:16px system-ui;margin:40px\">{}</p>", rustngo::i18n::tr("Cet article n'est plus gardé sur ce PC.")),
        }
    }

/// Nouvelle langue : les pages de l'interface sont rechargées avec leurs textes traduits.
    fn apply_language(&mut self) {
        rustngo::i18n::set(rustngo::i18n::resolve(&self.settings.language, &sys::system_lang()));
        let _ = self.toolbar.reload();
        if let Some(p) = &self.panel {
            let _ = p.reload();
        }
        if let Some(s) = &self.suggest {
            let _ = s.reload();
        }
        if let Some(s) = &self.sidebar {
            let _ = s.reload();
        }
        self.refresh_newtabs();
        // page « Paramètres » ouverte : refaite dans la nouvelle langue, sur la section de la langue
        let html = rustngo::i18n::page(&reglages_html(&self.vols_nonce));
        for t in self.tabs.iter().filter(|t| t.url == REGLAGES) {
            if let Some(wv) = &t.wv {
                let _ = wv.load_html(&html);
            }
        }
        if self.tabs.iter().any(|t| t.url == REGLAGES) {
            self.prefs_goto = "langue".into();
        }
        // images de scans déjà traduites : dans l'ancienne langue
        if let Ok(mut c) = self.scans_images.lock() {
            *c = Default::default();
        }
        self.scans_js = Rc::new(scans_script(&self.scans_nonce));
        #[cfg(windows)]
        let _ = sys::set_jump_list(self.settings.feature("vols"), self.settings.feature("library"));
        self.ui_dirty = true;
    }

    fn save_stats(&self) {
        let mut st = self.shared.stats.borrow_mut();
        if st.dirty {
            st.dirty = false;
            let _ = save_json(&self.paths.config.join("stats-bloqueur.json"), &*st);
        }
    }

    fn shutdown(&mut self) {
        if self.exiting {
            return;
        }
        self.exiting = true;
        if self.display_trial.take().is_some() {
            let _ = std::fs::remove_file(self.paths.data.join(DISPLAY_MARK));
        }
        self.save_stats();
        self.speaker.stop();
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
        self.pip = None;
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
            s.tabs.push(SessionTab { url: t.url.clone(), title: t.title.clone(), pinned: t.pinned, group: t.group });
        }
        let used: HashSet<u32> = s.tabs.iter().filter_map(|t| t.group).collect();
        s.groups = self.groups.iter().filter(|g| used.contains(&g.id)).cloned().collect();
        let _ = save_json(&self.paths.session(), &s);
        self.session_dirty = false;
    }

    // -------------------------------------------------------------- Boucle d'événements

    fn handle(&mut self, event: Event<Ev>, target: &tao::event_loop::EventLoopWindowTarget<Ev>, cf: &mut ControlFlow) {
        // RustNgo se ferme : plus rien à traiter (les derniers événements arrivent encore)
        if self.exiting {
            *cf = ControlFlow::Exit;
            return;
        }
        // fenêtre de la vidéo flottante : ses propres événements
        if let Event::WindowEvent { window_id, event: we, .. } = &event {
            if self.pip.as_ref().map(|p| p.window.id() == *window_id).unwrap_or(false) {
                match we {
                    WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.pip_layout(),
                    WindowEvent::CloseRequested => self.end_pip(),
                    _ => {}
                }
                return;
            }
        }
        match event {
            Event::NewEvents(StartCause::Init) => {}
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } | Event::WindowEvent { event: WindowEvent::ScaleFactorChanged { .. }, .. } => {
                self.hide_suggest();
                self.layout();
                // agrandie ou non : icône du bouton du milieu
                self.ui_dirty = true;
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
                if self.close_requested() {
                    self.shutdown();
                    *cf = ControlFlow::Exit;
                    return;
                }
                return;
            }
            Event::UserEvent(ev) => self.on_event(ev),
            _ => {}
        }
        if let Some(id) = self.pip_request.take() {
            self.open_pip_window(id, target);
        }
        if self.quit_requested {
            self.quit_requested = false;
            self.shutdown();
            *cf = ControlFlow::Exit;
            return;
        }
        if self.restart_requested {
            // « Redémarrer » : tout est enregistré, la nouvelle version rouvre les onglets (lancée une seule fois)
            self.restart_requested = false;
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
        // actions différées arrivées à échéance
        if self.timers.iter().any(|(at, _)| *at <= now) {
            let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.timers).into_iter().partition(|(at, _)| *at <= now);
            self.timers = rest;
            for (_, t) in due {
                self.on_timer(t);
            }
        }
        let mut wake = now + Duration::from_secs(20);
        if let Some(t) = self.timers.iter().map(|(at, _)| *at).min() {
            wake = wake.min(t.max(now + Duration::from_millis(10)));
        }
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
            self.shared.stats.borrow_mut().add(&today(), rustngo::stats::Kind::Net, d, None);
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
            self.push_prefs(None);
        }
    }

    /// Envoie l'état à la barre tout de suite (avant d'y écrire, par exemple pour renommer un groupe).
    fn flush_ui_now(&mut self) {
        self.ui_dirty = false;
        self.push_ui();
    }

    fn idx_of(&self, id: u32) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    fn on_event(&mut self, ev: Ev) {
        match ev {
            Ev::Toolbar(msg) => self.on_toolbar(&msg),
            Ev::FindRes(id, idx, count) => {
                if self.find_open && self.tabs.get(self.active).map(|t| t.id) == Some(id) {
                    self.find_res = (idx, count);
                    self.ui_dirty = true;
                }
            }
            Ev::Zoom(id, f) => self.on_zoom(id, f),
            Ev::PageText(id, r) => self.on_page_text(id, r),
            Ev::LibLoaded(series) => {
                if self.lib_check.as_ref().map(|c| c.series == series).unwrap_or(false) {
                    // les sites d'une seule page remplissent la liste des chapitres après le chargement
                    self.timers.retain(|(_, t)| *t != Timer::LibCollect(series.clone()));
                    self.timers.push((Instant::now() + Duration::from_millis(3500), Timer::LibCollect(series)));
                }
            }
            Ev::LibLinks(series, res) => self.lib_links(series, res),
            Ev::ShotMetrics(id, res) => self.capture_full(id, res),
            Ev::Shot(id, res) => self.shot_done(id, res),
            Ev::BancLoad(r) => self.banc_on_load(r),
            Ev::BancProbe(r) => self.banc_on_probe(r),
            Ev::BancPerf(r) => self.banc_on_perf(r),
            Ev::BancShot(r) => self.banc_on_shot(r),
            Ev::BancFn(l, r) => self.banc_on_fn(l, r),
            Ev::Versions(r) => {
                self.versions_busy = false;
                self.versions = Some(r);
                if self.panel_kind == "settings" {
                    self.panel_dirty = true;
                }
            }
            Ev::VersionReady(tag, older, r) => {
                self.upd_busy = false;
                self.installing.clear();
                match r {
                    Ok(_) => {
                        // version plus ancienne : RustNgo y reste (sinon il remonterait tout seul à la dernière)
                        self.settings.update_pin = if older { tag.clone() } else { String::new() };
                        if older {
                            self.settings.auto_update = false;
                        }
                        let _ = save_json(&self.paths.settings(), &self.settings);
                        debug_log(&self.paths, &format!("version {tag} téléchargée et vérifiée"));
                        self.notice = Some(Notice {
                            kind: "version".into(),
                            text: format!("La version {tag} est prête. Redémarrer pour l'utiliser ? Tes onglets seront rouverts."),
                            allow: "Redémarrer".into(),
                            always: String::new(),
                            deny: "Plus tard".into(),
                            good: true,
                            data: String::new(),
                        });
                        self.layout();
                        self.ui_dirty = true;
                    }
                    Err(e) => self.info("maj", &format!("La version {tag} n'a pas pu être installée : {e}.")),
                }
                if self.panel_kind == "settings" {
                    self.panel_dirty = true;
                }
            }
            Ev::Updated(manual, r) => {
                self.upd_busy = false;
                match r {
                    Ok(Some(tag)) => {
                        // dernière version demandée à la main : la version choisie avant n'est plus « épinglée »
                        if !self.settings.update_pin.is_empty() {
                            self.settings.update_pin.clear();
                            let _ = save_json(&self.paths.settings(), &self.settings);
                        }
                        debug_log(&self.paths, &format!("mise à jour {tag} téléchargée et vérifiée"));
                        self.check_ready_update(true);
                    }
                    Ok(None) if manual => self.info("maj", &format!("RustNgo est à jour (version {}).", env!("CARGO_PKG_VERSION"))),
                    Err(e) => {
                        debug_log(&self.paths, &format!("mise à jour : {e}"));
                        if manual {
                            self.info("maj", &format!("Mise à jour impossible pour l'instant : {e}."));
                        }
                    }
                    _ => {}
                }
                if self.panel_kind == "settings" {
                    self.panel_dirty = true;
                }
            }
            Ev::Sponsor(id, vid, segs) => {
                self.sb_cache.insert(vid.clone(), segs.clone());
                if self.sb_cache.len() > 300 {
                    self.sb_cache.clear();
                }
                if let Some(wv) = self.idx_of(id).and_then(|i| self.tabs[i].wv.as_ref()) {
                    wv2::exec_quiet(&wv.webview(), &format!("window.__rngPage&&window.__rngPage.sb({},{segs})", json!(vid)));
                }
            }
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
                        self.window.set_title(&format!("{} — RustNgo", if title.is_empty() { rustngo::i18n::tr("Nouvel onglet") } else { title.clone() }));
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
                                    let _ = wv.load_html(&rustngo::i18n::page(&vols_html(&self.vols_nonce)));
                                }
                            } else if real == NOUVEAUTES {
                                if let Some(wv) = &self.tabs[i].wv {
                                    let _ = wv.load_html(&rustngo::i18n::page(&NOUVEAUTES_HTML.replace("__VERSION__", env!("CARGO_PKG_VERSION"))));
                                }
                            } else if real == REGLAGES {
                                if let Some(wv) = &self.tabs[i].wv {
                                    let _ = wv.load_html(&rustngo::i18n::page(&reglages_html(&self.vols_nonce)));
                                }
                            } else if let Some(lid) = real.strip_prefix(LATER) {
                                let html = self.later_html(lid);
                                if let Some(wv) = &self.tabs[i].wv {
                                    let _ = wv.load_html(&html);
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
                // une vraie page (pas la page vide de départ) a fini de charger : si RustNgo tient
                // encore quelques secondes après, le mode d'affichage marche
                if !started && self.display_trial.is_some() && !url.starts_with("about:") && !self.timers.iter().any(|(_, t)| *t == Timer::DisplayOk) {
                    self.timers.push((Instant::now() + Duration::from_secs(4), Timer::DisplayOk));
                }
                if !started && self.diag_pages < 40 {
                    if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
                        self.diag_pages += 1;
                        debug_log(
                            &self.paths,
                            &format!(
                                "page {} : {} requêtes vues, {} bloquées, scriptlets {} Ko (total appels {}, réponses {}), moteur {} | filtre réseau : PAC {}×, {} connexions, {} coupées",
                                if t.private { "(onglet privé)".to_string() } else { host_of(&url) },
                                t.ts.seen.get(),
                                t.ts.blocked.get(),
                                t.ts.scriptlet_bytes.get() / 1024,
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
                    self.apply_zoom(i);
                    let t = &mut self.tabs[i];
                    if started {
                        t.favicon.clear();
                        t.chapter = None;
                        t.article = false;
                        if t.reader {
                            // la page suivante doit être un chapitre, sinon le mode lecture s'arrête
                            self.timers.retain(|(_, x)| *x != Timer::ReaderOff(id));
                            self.timers.push((Instant::now() + Duration::from_secs(10), Timer::ReaderOff(id)));
                        }
                        let t = &mut self.tabs[i];
                        if t.sec_url != t.url {
                            t.security.clear();
                            t.sec_dismissed = false;
                        }
                    } else if self.page_index.is_some() && t.url.starts_with("http") && !t.private {
                        self.capture_page_text(i);
                    }
                    let t = &mut self.tabs[i];
                    if !started && self.settings.security_checks && t.url.starts_with("http") {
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
                    // icône retenue pour la barre de favoris (pas en navigation privée)
                    if !self.tabs[i].private && self.bookmarks.contains(&self.tabs[i].url) {
                        let url = self.tabs[i].url.clone();
                        self.bookmarks.set_icon(&url, &uri);
                        self.bookmarks.save(&self.paths.bookmarks());
                    }
                    self.tabs[i].favicon = uri;
                    self.ui_dirty = true;
                }
            }
            Ev::FilterWake => {}
            Ev::ExtUnpacked(r) => self.ext_unpacked(r),
            Ev::ExtAdded(r, inst) => self.ext_added(r, inst),
            Ev::ExtList(list) => self.ext_sync(list),
            Ev::ExtCrx(url, path, private) => {
                if !self.settings.feature("extensions") {
                    // fonction coupée : on montre où la rallumer
                    self.open_settings("fonctions");
                } else if private {
                    self.ext_msg = rustngo::i18n::tr("Les extensions ne s'installent pas depuis un onglet privé.");
                    self.toggle_panel("extensions");
                } else {
                    let id = rustngo::extensions::crx_download_id(&url, &path).unwrap_or_default();
                    self.ext_install(&id);
                    if self.panel_kind != "extensions" || self.panel.is_none() {
                        self.toggle_panel("extensions");
                    }
                }
            }
            Ev::ExtBlur(id) => {
                // clic ailleurs : la fenêtre de l'extension se referme, comme dans Chrome
                if self.ext_popup.as_ref().map(|(p, _)| *p == id).unwrap_or(false) {
                    self.ext_popup = None;
                    self.ext_blur = Some((id, Instant::now()));
                    self.ui_dirty = true;
                }
            }
            Ev::OpenUrls(urls) => {
                let (tasks, urls): (Vec<String>, Vec<String>) = urls.into_iter().partition(|u| u.starts_with(TASK));
                for t in &tasks {
                    self.run_task(t);
                }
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
            Ev::VolsToken(id, rid, token, marker, trs, res) => {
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
                self.vols.trs = trs;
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
                self.shared.engine_full.set(true);
                if std::mem::take(&mut self.reload_on_engine) {
                    if let Some(wv) = self.active_wv() {
                        let _ = wv.reload();
                    }
                }
                // pages ouvertes au démarrage avant le bloqueur : rechargées pour recevoir leurs scriptlets
                let mut redone = 0;
                for t in &self.tabs {
                    if t.ts.bare.replace(false) {
                        if let Some(wv) = &t.wv {
                            let _ = wv.reload();
                            redone += 1;
                        }
                    }
                }
                if redone > 0 {
                    debug_log(&self.paths, &format!("bloqueur prêt : {redone} page(s) ouverte(s) avant lui rechargée(s)"));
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
                // Linux : mêmes listes, converties en règles que WebKit applique lui-même à chaque requête
                #[cfg(target_os = "linux")]
                {
                    let (dir, cookies, rules, p) = (self.paths.filters(), self.settings.hide_cookie_banners, self.settings.user_rules.join("\n"), self.proxy.clone());
                    let _ = std::thread::Builder::new().name("regles-webkit".into()).spawn(move || {
                        let (json, n) = filters::webkit_rules(&dir, cookies, &rules);
                        let id = format!("rustngo-{}", &rustngo::update::sha256_hex(json.as_bytes())[..16]);
                        let _ = p.send_event(Ev::CbRules(id, json, n));
                    });
                }
            }
            #[cfg(target_os = "linux")]
            Ev::CbRules(id, json, n) => {
                let paths = self.paths.clone();
                let t0 = Instant::now();
                wv2::install_rules(&self.paths.data.join("filtres-webkit"), &id, json, move |r| match r {
                    Ok(()) => debug_log(&paths, &format!("règles de blocage WebKit en place : {n} règles ({} ms)", t0.elapsed().as_millis())),
                    Err(e) => debug_log(&paths, &format!("règles de blocage WebKit refusées : {e}")),
                });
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
            Ev::Phone(ev) => self.on_phone(ev),
            Ev::Said(id, n, ok) => {
                if let Some(wv) = self.idx_of(id).and_then(|i| self.tabs[i].wv.as_ref()) {
                    let js = if ok { format!("window.__rngArticle&&window.__rngArticle.said({n})") } else { "window.__rngArticle&&window.__rngArticle.stop()".to_string() };
                    wv2::exec_quiet(&wv.webview(), &js);
                }
                if !ok {
                    self.info("reader", "La voix de l'appareil n'a pas pu parler : vérifie la sortie audio (son coupé, casque débranché ?).");
                }
            }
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
            #[cfg(windows)]
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let describe = |ok: usize| {
                let n = filters::LISTS.iter().filter(|l| cookies || !l.2).count();
                if ok == 0 {
                    format!("Listes de filtres : copies locales utilisées ({n} listes). Mise à jour impossible pour le moment.")
                } else {
                    format!("Listes de filtres à jour : {ok}/{n} (EasyList, EasyPrivacy, Liste FR, uBlock{}). Mise à jour automatique chaque jour.", if cookies { ", anti-bandeaux cookies" } else { "" })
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
        if let Some(sb) = &self.sidebar {
            let _ = sb.set_visible(!want);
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
        let tabs = if self.settings.vertical_tabs { 0.0 } else { TAB_H };
        tabs + BAR_H + if self.bm_visible() { BM_H } else { 0.0 } + if self.find_open { FIND_H } else { 0.0 } + if self.info_visible() { INFO_H } else { 0.0 }
    }

    /// Langue d'arrivée changée dans les Réglages : les pages ouvertes se retraduisent sans recharger
    /// (bulles, texte de la page, sous-titres), et les chapitres suivants reçoivent la nouvelle langue.
    fn retarget(&mut self, redo: bool) {
        self.scans_js = Rc::new(scans_script(&self.scans_nonce));
        let t = rustngo::scans::target();
        let info = json!({"offline": t.offline(), "localOnly": self.settings.translator == "local", "redo": redo});
        let scans = format!("window.__rngScans&&window.__rngScans.setLang({},{},{})", json!(t.code()), json!(self.settings.scans_target), info);
        for tab in &self.tabs {
            let Some(wv) = &tab.wv else { continue };
            if tab.ts.scans_on.get() {
                wv2::exec_quiet(&wv.webview(), &scans);
            }
            wv2::exec_quiet(&wv.webview(), "window.__rngTr&&window.__rngTr.relang&&window.__rngTr.relang()");
        }
    }

    // -------------------------------------------------------------- Extensions (Windows)

    /// Installe une extension depuis un lien du Chrome Web Store ou d'Edge Add-ons (ou son identifiant).
    fn ext_install(&mut self, input: &str) {
        if !self.ext_env {
            self.ext_msg = rustngo::i18n::tr("Les extensions sont coupées (Paramètres > Fonctions). Après les avoir rallumées, redémarre RustNgo.");
            self.panel_dirty = true;
            return;
        }
        if !cfg!(windows) {
            self.ext_msg = rustngo::i18n::tr("Les extensions de Chrome et d'Edge ne marchent que dans la version Windows.");
            self.panel_dirty = true;
            return;
        }
        let Some((store, id)) = rustngo::extensions::store_id(input) else {
            self.ext_msg = rustngo::i18n::tr("Lien non reconnu : colle l'adresse d'une extension du Chrome Web Store ou d'Edge Add-ons.");
            self.panel_dirty = true;
            return;
        };
        if self.ext_busy {
            return;
        }
        self.ext_busy = true;
        self.ext_msg = rustngo::i18n::tr("Téléchargement de l'extension…");
        self.panel_dirty = true;
        self.ui_dirty = true;
        let dir = self.paths.extensions_dir().join(rustngo::extensions::folder_name(store, &id));
        let proxy = self.proxy.clone();
        let version = wry::webview_version().unwrap_or_else(|_| "131.0.0.0".into());
        let _ = std::thread::Builder::new().name("extension".into()).spawn(move || {
            use rustngo::extensions as x;
            let r = (|| -> Result<x::Installed, String> {
                let url = x::crx_url(store, &id, &version).ok_or_else(|| rustngo::i18n::tr("boutique inconnue"))?;
                let (code, body) = sys::http_get_bytes(&url, &[], 200 * 1024 * 1024)?;
                if code != 200 || body.is_empty() {
                    return Err(rustngo::i18n::trf("la boutique répond {} (extension retirée, payante ou réservée à un pays ?)", &[&code]));
                }
                let (zip, key) = x::crx_parts(&body)?;
                x::unpack(zip, &dir)?;
                // la clé de l'éditeur garde à l'extension son identifiant de la boutique
                if let Some(k) = key.filter(|k| x::id_of_key(k) == id) {
                    x::set_manifest_key(&dir, &k)?;
                }
                let mut inst = x::read_manifest(&dir)?;
                inst.store = Some(store);
                inst.store_id = id.clone();
                Ok(inst)
            })();
            let _ = proxy.send_event(Ev::ExtUnpacked(r));
        });
    }

    /// Extension décompressée choisie sur le PC (fichier manifest.json de son dossier).
    fn ext_load_folder(&mut self) {
        #[cfg(windows)]
        use tao::platform::windows::WindowExtWindows;
        if !cfg!(windows) {
            return;
        }
        let Some(file) = sys::pick_file(self.window.hwnd(), &rustngo::i18n::tr("Choisis le fichier manifest.json de l'extension"), &[("manifest.json", "manifest.json")]) else { return };
        let Some(dir) = file.parent().map(|d| d.to_path_buf()) else { return };
        let r = rustngo::extensions::read_manifest(&dir).map(|mut i| {
            i.store = Some(rustngo::extensions::Store::Folder);
            i
        });
        self.ext_busy = true;
        self.ext_unpacked(r);
    }

    fn ext_unpacked(&mut self, r: Result<rustngo::extensions::Installed, String>) {
        match r {
            Err(e) => {
                self.ext_busy = false;
                self.ext_msg = rustngo::i18n::trf("Échec de l'installation : {}", &[&e]);
            }
            Ok(inst) => {
                self.ext_msg = rustngo::i18n::trf("Installation de « {} »…", &[&inst.name]);
                let p = self.proxy.clone();
                let dir = inst.dir.clone();
                wv2::ext_add(&self.toolbar.webview(), &dir, move |res| {
                    let _ = p.send_event(Ev::ExtAdded(res, inst));
                });
            }
        }
        self.panel_dirty = true;
        self.ui_dirty = true;
    }

    fn ext_added(&mut self, r: Result<(String, String), String>, mut inst: rustngo::extensions::Installed) {
        self.ext_busy = false;
        match r {
            Ok((id, name)) => {
                inst.id = id;
                if !name.is_empty() && !name.starts_with("__MSG_") {
                    inst.name = name;
                }
                // une mise à jour garde le réglage d'épinglage
                let old = self.exts.iter().find(|e| e.id == inst.id || (!inst.store_id.is_empty() && e.store_id == inst.store_id)).cloned();
                inst.pinned = old.as_ref().map(|o| o.pinned).unwrap_or(!inst.popup.is_empty());
                self.exts.retain(|e| e.id != inst.id && (inst.store_id.is_empty() || e.store_id != inst.store_id));
                inst.compat = rustngo::extensions::compat_of(&inst);
                // installée, et ce qu'il faut savoir tout de suite : le plus gênant, ou un doublon
                let warn = inst.compat.issues.first().or(Some(&inst.compat.overlap).filter(|o| !o.is_empty())).map(|w| rustngo::i18n::tr(w));
                self.ext_msg = match warn {
                    Some(w) => rustngo::i18n::trf("Extension installée : {}. À savoir : {}", &[&inst.name, &w]),
                    None => rustngo::i18n::trf("Extension installée : {}", &[&inst.name]),
                };
                self.exts.push(inst);
                let _ = save_json(&self.paths.extensions(), &self.exts);
            }
            Err(e) => {
                // ancien format refusé par le moteur : le dire clairement plutôt qu'un code d'erreur
                let c = rustngo::extensions::compat_of(&inst);
                self.ext_msg = if c.level == "old" {
                    rustngo::i18n::trf("« {} » n'a pas pu être installée : c'est une extension à l'ancien format (Manifest V2), que Chrome, Edge et RustNgo ne chargent plus. Cherche une version récente ou une extension qui la remplace.", &[&inst.name])
                } else {
                    rustngo::i18n::trf("Échec de l'installation : {}", &[&e])
                };
            }
        }
        self.panel_dirty = true;
        self.ui_dirty = true;
    }

    /// Au démarrage : WebView2 retire une extension dont les fichiers ont changé ; elle est reposée.
    fn ext_sync(&mut self, list: Vec<(String, String, bool)>) {
        let dirs: Vec<std::path::PathBuf> = self.exts.iter().filter(|e| !list.iter().any(|(id, _, _)| *id == e.id) && e.dir.join("manifest.json").is_file()).map(|e| e.dir.clone()).collect();
        for e in self.exts.iter_mut() {
            if let Some((_, _, on)) = list.iter().find(|(id, _, _)| *id == e.id) {
                e.enabled = *on;
            }
        }
        for dir in dirs {
            if let Some(inst) = self.exts.iter().find(|e| e.dir == dir).cloned() {
                let p = self.proxy.clone();
                wv2::ext_add(&self.toolbar.webview(), &dir, move |res| {
                    let _ = p.send_event(Ev::ExtAdded(res, inst));
                });
            }
        }
        self.ui_dirty = true;
    }

    fn ext_remove(&mut self, id: &str) {
        let Some(i) = self.exts.iter().position(|e| e.id == id) else { return };
        let e = self.exts.remove(i);
        wv2::ext_act(&self.toolbar.webview(), id, wv2::ExtAct::Remove);
        // le dossier décompressé par RustNgo (jamais un dossier choisi sur le PC)
        if e.dir.starts_with(self.paths.extensions_dir()) {
            let _ = std::fs::remove_dir_all(&e.dir);
        }
        if self.ext_popup.as_ref().map(|(p, _)| p == id).unwrap_or(false) {
            self.ext_popup = None;
        }
        let _ = save_json(&self.paths.extensions(), &self.exts);
        self.ext_msg = rustngo::i18n::trf("Extension retirée : {}", &[&e.name]);
        self.panel_dirty = true;
        self.ui_dirty = true;
    }

    /// Icône d'une extension (image en data:), pour la barre et le panneau.
    fn ext_icon(e: &rustngo::extensions::Installed) -> String {
        if e.icon.is_empty() || e.icon.contains("..") {
            return String::new();
        }
        let path = e.dir.join(&e.icon);
        let mime = if e.icon.ends_with(".svg") { "image/svg+xml" } else { "image/png" };
        match std::fs::read(&path) {
            Ok(b) if b.len() < 200_000 => format!("data:{mime};base64,{}", rustngo::util::b64_encode(&b)),
            _ => String::new(),
        }
    }

    /// Ouvre (ou referme) la fenêtre d'une extension sous la barre d'outils, à droite.
    fn ext_popup_toggle(&mut self, id: &str) {
        let same = self.ext_popup.as_ref().map(|(p, _)| p == id).unwrap_or(false);
        self.ext_popup = None;
        self.ui_dirty = true;
        // le clic sur le bouton vient de la refermer (perte du focus) : ne pas la rouvrir aussitôt
        let just_closed = self.ext_blur.take().map(|(p, t)| p == id && t.elapsed() < Duration::from_millis(400)).unwrap_or(false);
        if same || just_closed {
            return;
        }
        let Some(e) = self.exts.iter().find(|e| e.id == id) else { return };
        if !e.enabled {
            return;
        }
        let page = if !e.popup.is_empty() { e.popup.clone() } else { e.options.clone() };
        if page.is_empty() {
            self.ext_msg = rustngo::i18n::trf("« {} » n'a pas de fenêtre : elle agit directement dans les pages.", &[&e.name]);
            self.toggle_panel("extensions");
            return;
        }
        let url = format!("chrome-extension://{}/{}", e.id, page);
        let (w, h) = self.client_size();
        let top = self.top_height();
        let (pw, ph) = (380.0f64.min(w - 16.0), (h - top - 8.0).clamp(120.0, 600.0));
        let p = self.proxy.clone();
        self.ext_popup = new_builder()
            .with_environment(self.env.clone())
            .with_url(&url)
            .with_bounds(rect(w - pw - 8.0, top, pw, ph))
            // un lien de la fenêtre d'extension s'ouvre dans un onglet (sauf les vraies fenêtres de connexion)
            .with_new_window_req_handler(move |url, features| {
                if features.size.is_some() || url.is_empty() || url == "about:blank" {
                    NewWindowResponse::Allow
                } else {
                    let _ = p.send_event(Ev::NewTab(url));
                    NewWindowResponse::Deny
                }
            })
            .build_child(&self.window)
            .ok()
            .map(|v| {
                let _ = v.focus();
                let (p, ext) = (self.proxy.clone(), id.to_string());
                wv2::on_lost_focus(&v.controller(), move || {
                    let _ = p.send_event(Ev::ExtBlur(ext.clone()));
                });
                (id.to_string(), v)
            });
    }

    /// Menu du bouton des extensions.
    fn ext_menu(&mut self, x: f64, y: f64) {
        use sys::MenuItem as M;
        let list: Vec<(String, String, bool)> = self.exts.iter().map(|e| (e.id.clone(), e.name.clone(), e.enabled)).collect();
        let mut items: Vec<M> = list.iter().enumerate().map(|(i, (_, name, on))| M::when(i as u32 + 1, name, *on)).collect();
        if items.is_empty() {
            items.push(M::when(9_000, "Aucune extension pour le moment", false));
        }
        items.push(M::Sep);
        items.push(M::new(9_001, "Gérer les extensions…"));
        items.push(M::new(9_002, "Chrome Web Store"));
        items.push(M::new(9_003, "Edge Add-ons"));
        let pick = self.popup(&items, x, y, false);
        match pick {
            9_001 => self.toggle_panel("extensions"),
            9_002 => self.open_tab("https://chromewebstore.google.com/category/extensions", false, true, true),
            9_003 => self.open_tab("https://microsoftedge.microsoft.com/addons/Microsoft-Edge-Extensions-Home", false, true, true),
            n if n >= 1 && (n as usize) <= list.len() => {
                let id = list[n as usize - 1].0.clone();
                self.ext_popup_toggle(&id);
            }
            _ => {}
        }
    }

    /// Données des extensions pour le panneau.
    fn ext_panel(&self) -> Value {
        let items: Vec<Value> = self
            .exts
            .iter()
            .map(|e| {
                json!({"id": e.id, "name": e.name, "version": e.version, "store": e.store, "enabled": e.enabled, "pinned": e.pinned,
                       "popup": !e.popup.is_empty(), "options": !e.options.is_empty(), "icon": Self::ext_icon(e), "compat": e.compat})
            })
            .collect();
        json!({"on": cfg!(windows), "items": items, "busy": self.ext_busy, "message": self.ext_msg})
    }

    /// Nom affiché d'un bouton facultatif de la barre d'outils.
    fn tb_label(b: &str) -> &'static str {
        match b {
            "priv" => "Navigation privée",
            "extensions" => "Extensions",
            "vols" => "Vols pas chers",
            "scans" => "Traduire les scans",
            "library" => "Bibliothèque de scans",
            "bookmarks" => "Favoris",
            "downloads" => "Téléchargements",
            "history" => "Historique",
            "system" => "Nettoyage et optimisation",
            "claude" => "Accès Claude",
            _ => "",
        }
    }

    /// Affiche ou retire un bouton de la barre (l'ordre reste celui de la barre).
    fn toggle_tb_button(&mut self, b: &str) {
        let mut on: Vec<String> = self.settings.toolbar_buttons.clone();
        if on.iter().any(|x| x == b) {
            on.retain(|x| x != b);
        } else {
            on.push(b.to_string());
        }
        let ordered: Vec<&str> = rustngo::store::TOOLBAR_BUTTONS.iter().copied().filter(|x| on.iter().any(|o| o == x)).collect();
        self.set_setting("toolbar_buttons", json!(ordered));
        self.ui_dirty = true;
    }

    /// Menu ⋮ de la barre d'outils : toutes les fonctions, y compris celles dont le bouton est caché.
    /// Fonctions coupées ou rallumées : panneau fermé, traduction des scans arrêtée, raccourcis
    /// de la barre des tâches à jour.
    fn apply_features(&mut self, scans_cut: bool) {
        if scans_cut {
            for t in &self.tabs {
                if t.ts.scans_on.replace(false) {
                    if let Some(wv) = &t.wv {
                        wv2::exec_quiet(&wv.webview(), "window.__rngScans&&window.__rngScans.stop()");
                    }
                }
            }
            let a = self.active;
            self.sync_image_hook(a);
        }
        if self.panel.is_some() && rustngo::store::feature_of(&self.panel_kind).map(|f| !self.settings.feature(f)).unwrap_or(false) {
            self.close_panel();
        }
        if self.ext_popup.is_some() && !self.settings.feature("extensions") {
            self.ext_popup = None;
        }
        #[cfg(windows)]
        let _ = sys::set_jump_list(self.settings.feature("vols"), self.settings.feature("library"));
        self.layout();
        self.ui_dirty = true;
        self.panel_dirty = true;
    }

    fn main_menu(&mut self, x: f64, y: f64) {
        use sys::MenuItem as M;
        let scans_on = self.tabs.get(self.active).map(|t| t.ts.scans_on.get()).unwrap_or(false);
        let private = self.tabs.get(self.active).map(|t| t.private).unwrap_or(false);
        let f = |k: &str| self.settings.feature(k);
        let exts = cfg!(windows) && f("extensions");
        let mut tools: Vec<M> = Vec::new();
        for (i, b) in rustngo::store::TOOLBAR_BUTTONS.iter().enumerate() {
            if !self.tb_available(b) {
                continue;
            }
            tools.push(M::check(100 + i as u32, Self::tb_label(b), self.settings.toolbar_buttons.iter().any(|x| x == b)));
        }
        tools.push(M::Sep);
        tools.push(M::new(130, "Remettre la barre d'origine"));
        // outils plus rares : rangés dans un sous-menu, comme dans Chrome
        let mut more = vec![M::new(21, "Mode lecture"), M::new(22, "Rechercher dans la page"), M::new(24, "Capture de la page"), M::new(25, "Lire à voix haute")];
        if f("system") || f("sync") || f("claude") {
            more.push(M::Sep);
        }
        if f("system") {
            more.push(M::new(30, "Nettoyage et optimisation"));
        }
        if f("sync") {
            more.push(M::new(31, "Synchronisation avec le téléphone"));
        }
        if f("claude") {
            more.push(M::new(32, "Accès Claude"));
        }
        more.extend([M::Sep, M::new(41, "Nouveautés")]);
        let mut items = vec![M::new(1, "Nouvel onglet"), M::check(2, "Navigation privée dans cet onglet", private), M::Sep, M::new(10, "Historique"), M::new(11, "Téléchargements"), M::new(12, "Favoris")];
        if f("library") {
            items.push(M::new(13, "Bibliothèque de scans"));
        }
        if exts {
            items.push(M::new(14, "Extensions"));
        }
        if f("scans") || f("vols") {
            items.push(M::Sep);
        }
        if f("scans") {
            items.push(M::check(20, "Traduire les scans", scans_on));
        }
        if f("vols") {
            items.push(M::new(23, "Vols pas chers"));
        }
        items.extend([
            M::Sub { label: rustngo::i18n::tr("Plus d'outils"), items: more },
            M::Sep,
            M::Sub { label: rustngo::i18n::tr("Barre d'outils"), items: tools },
            M::new(40, "Paramètres"),
        ]);
        match self.popup(&items, x, y, false) {
            1 => self.action("newTab"),
            2 => self.action("togglePrivate"),
            10 => self.toggle_panel("history"),
            11 => self.toggle_panel("downloads"),
            12 => self.toggle_panel("bookmarks"),
            13 => self.toggle_panel("library"),
            14 => self.toggle_panel("extensions"),
            20 => self.action("scans"),
            21 => self.action("reader"),
            22 => self.action("find"),
            23 => self.action("vols"),
            24 => self.action("screenshot"),
            25 => self.action("speak"),
            30 => self.toggle_panel("system"),
            31 => self.toggle_panel("sync"),
            32 => self.toggle_panel("claude"),
            40 => self.open_settings(""),
            41 => self.action("nouveautes"),
            130 => {
                self.set_setting("toolbar_buttons", json!(rustngo::store::toolbar_default()));
                self.ui_dirty = true;
            }
            n if (100..100 + rustngo::store::TOOLBAR_BUTTONS.len() as u32).contains(&n) => {
                let b = rustngo::store::TOOLBAR_BUTTONS[(n - 100) as usize];
                self.toggle_tb_button(b);
            }
            _ => {}
        }
    }

    /// Bouton facultatif proposable dans la barre (fonction active, et extensions sous Windows seulement).
    fn tb_available(&self, b: &str) -> bool {
        if b == "extensions" && !cfg!(windows) {
            return false;
        }
        rustngo::store::feature_of(b).map(|f| self.settings.feature(f)).unwrap_or(true)
    }

    /// Barre de favoris affichée ? (réglage : toujours, sur les nouveaux onglets, jamais)
    fn bm_visible(&self) -> bool {
        if self.is_fullscreen() {
            return false;
        }
        match self.settings.bookmarks_bar.as_str() {
            "always" => true,
            "never" => false,
            _ => self.tabs.get(self.active).map(|t| t.url.is_empty() || t.url == NEWTAB || t.url == "about:blank").unwrap_or(false),
        }
    }

    /// Ce que la barre de favoris affiche (pour la barre d'outils).
    fn bm_json(&self) -> Value {
        if !self.bm_visible() {
            return Value::Null;
        }
        let items: Vec<Value> = self
            .bookmarks
            .bar()
            .into_iter()
            .take(200)
            .map(|e| match e {
                rustngo::store::BarEntry::Link { url, title, icon } => json!({"k": "l", "u": url, "t": title, "i": icon}),
                rustngo::store::BarEntry::Folder { name, path } => json!({"k": "f", "n": name, "p": path}),
            })
            .collect();
        json!({"items": items, "other": self.bookmarks.has_others()})
    }

    /// Ouvre un favori : dans l'onglet courant, un nouvel onglet ou un onglet privé.
    fn bm_open(&mut self, url: &str, how: u8) {
        if !url.starts_with("http") && !url.starts_with("file:") {
            return;
        }
        match how {
            1 => self.open_tab(url, false, true, true),
            2 => self.open_tab(url, true, true, true),
            3 => self.open_tab(url, false, false, true),
            _ => self.navigate(url, false),
        }
    }

    /// Menu natif d'un dossier de favoris (sous-dossiers en sous-menus), puis ouverture du choix.
    fn bm_folder_menu(&mut self, roots: &[String], x: f64, y: f64) {
        fn fill(b: &Bookmarks, path: &str, urls: &mut Vec<String>, depth: usize) -> Vec<sys::MenuItem> {
            let v = b.folder(path);
            let mut items = Vec::new();
            if depth < 5 {
                for f in &v.folders {
                    let name = f.rsplit(" / ").next().unwrap_or(f);
                    let sub = fill(b, f, urls, depth + 1);
                    if !sub.is_empty() {
                        items.push(sys::MenuItem::Sub { label: name.to_string(), items: sub });
                    }
                }
            }
            for (u, t) in v.links.iter().take(300) {
                urls.push(u.clone());
                let label: String = if t.trim().is_empty() { u.clone() } else { t.clone() };
                items.push(sys::MenuItem::new(urls.len() as u32, &label.chars().take(70).collect::<String>()));
            }
            items
        }
        let mut urls: Vec<String> = Vec::new();
        let mut items = Vec::new();
        if roots.len() == 1 {
            items = fill(&self.bookmarks, &roots[0], &mut urls, 0);
        } else {
            for r in roots {
                let sub = fill(&self.bookmarks, r, &mut urls, 1);
                if !sub.is_empty() {
                    items.push(sys::MenuItem::Sub { label: rustngo::i18n::tr(r), items: sub });
                }
            }
        }
        if items.is_empty() {
            return;
        }
        let n = urls.len() as u32;
        // tout ouvrir dans des onglets (dossier simple)
        if roots.len() == 1 && n > 1 {
            items.push(sys::MenuItem::Sep);
            items.push(sys::MenuItem::new(10_000, &rustngo::i18n::trf("Tout ouvrir ({} onglets)", &[&n])));
        }
        let pick = self.popup(&items, x, y, false);
        if pick == 10_000 {
            for u in urls.iter().take(30) {
                self.open_tab(u, false, false, true);
            }
        } else if pick >= 1 && pick <= n {
            let u = urls[pick as usize - 1].clone();
            self.bm_open(&u, 0);
        }
    }

    /// Menu d'un favori de la barre (ou de la barre elle-même si `url` est vide).
    fn bm_menu(&mut self, url: &str, x: f64, y: f64) {
        use sys::MenuItem as M;
        let mode = self.settings.bookmarks_bar.clone();
        let mut items = Vec::new();
        if !url.is_empty() {
            items.extend([
                M::new(1, "Ouvrir"),
                M::new(2, "Ouvrir dans un nouvel onglet"),
                M::new(3, "Ouvrir en navigation privée"),
                M::Sep,
                M::new(4, "Modifier…"),
                M::new(5, "Retirer des favoris"),
                M::Sep,
            ]);
        } else {
            let can = self.tabs.get(self.active).map(|t| t.url.starts_with("http") && !self.bookmarks.contains(&t.url)).unwrap_or(false);
            items.push(M::when(6, "Ajouter cette page à la barre", can));
            items.push(M::Sep);
        }
        items.push(M::Sub {
            label: rustngo::i18n::tr("Afficher la barre de favoris").to_string(),
            items: vec![
                M::check(11, "Toujours", mode == "always"),
                M::check(12, "Seulement sur les nouveaux onglets", mode == "newtab"),
                M::check(13, "Jamais", mode == "never"),
            ],
        });
        items.push(M::new(14, "Gérer les favoris…"));
        let pick = self.popup(&items, x, y, false);
        match pick {
            1 => self.bm_open(url, 0),
            2 => self.bm_open(url, 3),
            3 => self.bm_open(url, 2),
            4 => {
                self.bm_edit = Some(url.to_string());
                if self.panel_kind != "bookmarks" || self.panel.is_none() {
                    self.toggle_panel("bookmarks");
                }
                self.panel_dirty = true;
            }
            5 => {
                self.bookmarks.remove(url);
                self.bookmarks.save(&self.paths.bookmarks());
                self.ui_dirty = true;
                self.panel_dirty = true;
            }
            6 => self.toggle_star(),
            11..=13 => {
                let v = ["always", "newtab", "never"][(pick - 11) as usize];
                self.set_setting("bookmarks_bar", json!(v));
            }
            14 => {
                if self.panel_kind != "bookmarks" || self.panel.is_none() {
                    self.toggle_panel("bookmarks");
                }
            }
            _ => {}
        }
    }

    /// Largeur de la barre d'onglets sur le côté (0 sans elle).
    fn side_width(&self) -> f64 {
        if self.settings.vertical_tabs && self.sidebar.is_some() && !self.is_fullscreen() {
            SIDE_W.min(self.client_size().0 * 0.4)
        } else {
            0.0
        }
    }

    /// Crée ou retire la barre d'onglets sur le côté selon le réglage.
    fn sync_sidebar(&mut self) {
        if self.settings.vertical_tabs && self.sidebar.is_none() {
            let p = self.proxy.clone();
            self.sidebar = new_builder()
                .with_environment(self.env.clone())
                .with_ui_protocol()
                .with_url("rustngo://localhost/toolbar.html?side=1")
                .with_bounds(rect(0.0, self.top_height(), SIDE_W, 100.0))
                .with_ipc_handler(move |req| {
                    if ui_origin_ok(req.uri()) {
                        let _ = p.send_event(Ev::Toolbar(req.into_body()));
                    }
                })
                .with_browser_accelerator_keys(false)
                .build_child(&self.window)
                .ok();
        } else if !self.settings.vertical_tabs {
            self.sidebar = None;
        }
        self.layout();
        self.ui_dirty = true;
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
            || self.notice.is_some()
    }

    fn client_size(&self) -> (f64, f64) {
        let s = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
        (s.width, s.height)
    }

    fn content_rect(&self) -> Rect {
        let (w, h) = self.client_size();
        let top = self.top_height();
        let side = self.side_width();
        let pw = if self.panel.is_some() && !self.is_fullscreen() { PANEL_W.min(w * 0.6) } else { 0.0 };
        rect(side, top, w - pw - side, h - top)
    }

    fn layout(&mut self) {
        let (w, h) = self.client_size();
        let top = self.top_height();
        if let Some((_, v)) = &self.ext_popup {
            let (pw, ph) = (380.0f64.min(w - 16.0), (h - top - 8.0).clamp(120.0, 600.0));
            let _ = v.set_bounds(rect(w - pw - 8.0, top, pw, ph));
        }
        let _ = self.toolbar.set_bounds(rect(0.0, 0.0, w, top));
        if let Some(sb) = &self.sidebar {
            let side = self.side_width();
            let _ = sb.set_visible(side > 0.0);
            let _ = sb.set_bounds(rect(0.0, top, side.max(1.0), h - top));
        }
        let cr = self.content_rect();
        if let Some(p) = &self.panel {
            let pw = PANEL_W.min(w * 0.6);
            let _ = p.set_bounds(rect(w - pw, top, pw, h - top));
        }
        let pip = self.pip_tab();
        for t in &self.tabs {
            if Some(t.id) == pip {
                continue;
            }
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
        // mode économie : formats vidéo légers et pas de préchargement
        let eco = self.eco_active();
        let light = self.settings.light_video || eco;
        let cfg = json!({
            "noAv1": light && known && hw & 1 == 0,
            "noVp9": light && known && hw & 2 == 0,
            "preload": self.settings.preload_links && !private && !eco,
        });
        PERF_JS.replace("__PERF__", &cfg.to_string())
    }

    /// Index du texte des pages : ouvert quand l'historique est gardé sur le disque et que le réglage
    /// est actif ; vidé dans le cas contraire.
    fn sync_page_index(&mut self) {
        let want = self.settings.history_text && self.settings.history_days != 0;
        let path = self.paths.data.join("historique-texte.sqlite");
        if want && self.page_index.is_none() {
            self.page_index = rustngo::fulltext::PageIndex::open(&path).map(|ix| Arc::new(Mutex::new(ix)));
            if self.settings.history_days > 0 {
                let before = now_ms().saturating_sub(self.settings.history_days as u64 * 86_400_000);
                self.with_index(move |ix| ix.prune_before(before));
            }
        } else if !want {
            if let Some(ix) = self.page_index.take() {
                if let Ok(ix) = ix.lock() {
                    ix.clear();
                }
            } else if path.exists() {
                if let Some(ix) = rustngo::fulltext::PageIndex::open(&path) {
                    ix.clear();
                }
            }
        }
    }

    /// Travail sur l'index hors du fil de l'interface.
    fn with_index(&self, f: impl FnOnce(&rustngo::fulltext::PageIndex) + Send + 'static) {
        if let Some(ix) = self.page_index.clone() {
            let _ = std::thread::Builder::new().name("index".into()).spawn(move || {
                if let Ok(ix) = ix.lock() {
                    f(&ix);
                }
            });
        }
    }

    /// Page chargée : son texte est gardé pour la recherche dans l'historique (sauf en privé,
    /// sur les sites sensibles et les pages de connexion).
    fn capture_page_text(&self, i: usize) {
        let Some(t) = self.tabs.get(i) else { return };
        if self.page_index.is_none() || t.private || !t.url.starts_with("http") {
            return;
        }
        if rustngo::fulltext::sensitive_host(&host_of(&t.url), &self.settings.claude_blocked_sites) {
            return;
        }
        let Some(wv) = &t.wv else { return };
        let p = self.proxy.clone();
        let id = t.id;
        wv2::exec(&wv.webview(), "window.__rngPage?JSON.stringify(window.__rngPage.text()):''", move |res| {
            if let Some(r) = res {
                let _ = p.send_event(Ev::PageText(id, r));
            }
        });
    }

    fn on_page_text(&mut self, id: u32, res: String) {
        // le résultat est une chaîne JSON qui contient elle-même du JSON
        let Some(inner) = serde_json::from_str::<String>(&res).ok() else { return };
        let Ok(m) = serde_json::from_str::<Value>(&inner) else { return };
        let Some(t) = self.idx_of(id).map(|i| &self.tabs[i]) else { return };
        let url = m["url"].as_str().unwrap_or("").to_string();
        let text = m["text"].as_str().unwrap_or("").to_string();
        if t.private || url != t.url || text.chars().count() < 200 {
            return;
        }
        let title = m["title"].as_str().unwrap_or("").to_string();
        self.with_index(move |ix| ix.put(&url, &title, &text, now_ms()));
    }

    /// Réglages du script d'aide des pages.
    fn page_cfg(&self) -> Value {
        let s = &self.settings;
        // sous Windows, le mode sombre est celui de Chromium (images intactes) : la page n'inverse plus ses couleurs
        json!({"gestures": s.mouse_gestures, "dark": {"mode": s.dark_mode, "on": s.dark_on, "off": s.dark_off, "native": cfg!(windows)}, "copy": s.copy_sites, "sb": s.sponsorblock,
               "ytwall": s.adblock_enabled && s.adblock_youtube})
    }

    fn page_script(&self) -> String {
        bridge(rustngo::i18n::localize_script(&PAGE_JS.replace("__PAGENONCE__", &self.page_nonce).replace("__PAGECFG__", &self.page_cfg().to_string())))
    }

    /// Réglages changés : les pages déjà ouvertes les prennent tout de suite.
    fn push_page_cfg(&self) {
        let js = format!("window.__rngPage&&window.__rngPage.cfg({})", self.page_cfg());
        for t in &self.tabs {
            if let Some(wv) = &t.wv {
                wv2::exec_quiet(&wv.webview(), &js);
            }
        }
    }

    /// Messages du script d'aide des pages.
    fn on_page(&mut self, id: u32, m: Value) {
        if m["n"].as_str() != Some(self.page_nonce.as_str()) {
            return;
        }
        let Some(i) = self.idx_of(id) else { return };
        match m["op"].as_str().unwrap_or("") {
            "gesture" if self.settings.mouse_gestures => match m["g"].as_str().unwrap_or("") {
                "L" => {
                    if let Some(wv) = &self.tabs[i].wv {
                        let _ = wv.go_back();
                    }
                }
                "R" => {
                    if let Some(wv) = &self.tabs[i].wv {
                        let _ = wv.go_forward();
                    }
                }
                "D" => {
                    let private = self.tabs[i].private;
                    self.active = i;
                    self.open_tab(NEWTAB, private, true, true);
                    self.focus_address();
                }
                "DR" => self.close_tab(i),
                "UD" => {
                    if let Some(wv) = &self.tabs[i].wv {
                        let _ = wv.reload();
                    }
                }
                _ => {}
            },
            "chapter" => {
                let s = |k: &str, n: usize| -> String { m[k].as_str().unwrap_or("").chars().take(n).collect() };
                let url = s("url", 2000);
                // une page ne parle que d'elle-même
                if host_of(&url) != host_of(&self.tabs[i].url) {
                    return;
                }
                let link = |k: &str| -> String {
                    let u = s(k, 2000);
                    if u.starts_with("http") && host_of(&u) == host_of(&url) { u } else { String::new() }
                };
                let cover = s("cover", 2000);
                let (series_url, next, prev) = (link("seriesUrl"), link("next"), link("prev"));
                let c = rustngo::library::ChapterInfo {
                    series: s("series", 200),
                    name: s("name", 120),
                    num: m["num"].as_f64().filter(|n| n.is_finite() && *n >= 0.0).unwrap_or(0.0),
                    url,
                    series_url,
                    cover: if cover.starts_with("https://") { cover } else { String::new() },
                    next,
                    prev,
                };
                if c.series.is_empty() {
                    return;
                }
                let private = self.tabs[i].private;
                if !private && self.settings.feature("library") && self.library.on_read(&c) {
                    let _ = save_json(&self.paths.library(), &self.library);
                    if self.panel_kind == "library" {
                        self.panel_dirty = true;
                    }
                }
                let t = &mut self.tabs[i];
                t.chapter = Some(c);
                // mode lecture gardé d'un chapitre à l'autre
                if t.reader {
                    self.timers.retain(|(_, x)| *x != Timer::ReaderOff(id));
                    if let Some(wv) = &t.wv {
                        wv2::exec_quiet(&wv.webview(), "window.__rngPage&&window.__rngPage.reader(true)");
                    }
                }
                if i == self.active {
                    self.ui_dirty = true;
                }
            }
            "progress" => {
                // où en est la lecture (jamais en navigation privée)
                if !self.tabs[i].private {
                    let series: String = m["series"].as_str().unwrap_or("").chars().take(200).collect();
                    let url = m["url"].as_str().unwrap_or("");
                    if host_of(url) == host_of(&self.tabs[i].url) {
                        let title = m["title"].as_str().unwrap_or("");
                        let frac = m["frac"].as_f64().unwrap_or(0.0) as f32;
                        self.reading.update(&series, title, url, frac);
                        let _ = save_json(&self.paths.reading(), &self.reading);
                    }
                }
            }
            "reader" => {
                if !m["on"].as_bool().unwrap_or(true) {
                    self.reader_off(i);
                }
            }
            // YouTube coupe la lecture malgré les correctifs : noté, et deux issues proposées dans la page
            "ytwall" => {
                let text = m["text"].as_str().unwrap_or("");
                match rustngo::filters::youtube_wall_kind(text) {
                    "bloqueur" => {}
                    kind => {
                        // contrôle anti-robot ou autre erreur : pas d'avis « bloqueur repéré »
                        let what = if kind == "robot" { "contrôle anti-robot (pas le bloqueur)" } else { "erreur de lecture" };
                        debug_log(&self.paths, &format!("youtube : {what} : {}", text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect::<String>()));
                        return;
                    }
                }
                if let Some(wv) = &self.tabs[i].wv {
                    let id = m["id"].as_str().unwrap_or("").replace(['\\', '\''], "");
                    wv2::exec_quiet(&wv.webview(), &format!("window.__rngPage&&window.__rngPage.ytNotice('{id}')"));
                }
                let age = std::fs::metadata(self.paths.filters().join("ublock-quick-fixes.txt"))
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .map(|d| format!("{} h", d.as_secs() / 3600))
                    .unwrap_or_else(|| "absentes".into());
                debug_log(&self.paths, &format!("youtube : mur anti-bloqueur affiché (scriptlets {} Ko, listes uBlock de {age})", self.tabs[i].ts.scriptlet_bytes.get() / 1024));
            }
            "ytretry" => {
                // listes téléchargées à nouveau, puis la page est rechargée quand le moteur arrive
                self.tabs[i].ts.bare.set(true);
                self.start_filters(true);
            }
            "ytallow" => {
                let mut list = self.settings.adblock_allowlist.clone();
                if !list.iter().any(|p| host_matches("youtube.com", p)) {
                    list.push("youtube.com".into());
                    self.set_setting("adblock_allowlist", json!(list));
                }
            }
            "article" => {
                self.tabs[i].article = m["ok"].as_bool().unwrap_or(false);
                if i == self.active {
                    self.ui_dirty = true;
                }
            }
            "sb" => {
                let vid = m["id"].as_str().unwrap_or("").to_string();
                let yt = host_matches(&host_of(&self.tabs[i].url), "youtube.com");
                if !self.settings.sponsorblock || !yt || !rustngo::sponsor::valid_id(&vid) {
                    return;
                }
                if let Some(segs) = self.sb_cache.get(&vid).cloned() {
                    let _ = self.proxy.send_event(Ev::Sponsor(id, vid, segs));
                    return;
                }
                let p = self.proxy.clone();
                let _ = std::thread::Builder::new().name("sponsorblock".into()).spawn(move || {
                    let segs = sys::http_get_public(&rustngo::sponsor::request_url(&vid), &[], 1 << 20)
                        .ok()
                        .filter(|(code, _)| *code == 200)
                        .map(|(_, body)| rustngo::sponsor::segments_for(&vid, &String::from_utf8_lossy(&body)))
                        .unwrap_or_default();
                    let _ = p.send_event(Ev::Sponsor(id, vid, serde_json::to_string(&segs).unwrap_or_else(|_| "[]".into())));
                });
            }
            "zone" => {
                let f = |k: &str| m[k].as_f64().filter(|v| v.is_finite()).unwrap_or(0.0);
                let (w, h) = (f("w").clamp(1.0, 8000.0), f("h").clamp(1.0, 16000.0));
                let scale = f("dpr").clamp(1.0, 3.0);
                let params = json!({"format": "png", "captureBeyondViewport": true, "fromSurface": true, "clip": {"x": f("x").max(0.0), "y": f("y").max(0.0), "width": w, "height": h, "scale": scale}});
                self.timers.push((Instant::now() + Duration::from_millis(60), Timer::Capture(id, params.to_string())));
            }
            "readerPrefs" => {
                if let Ok(p) = serde_json::from_value::<ReaderPrefs>(m["prefs"].clone()) {
                    self.settings.reader_prefs = p.sanitized();
                    let _ = save_json(&self.paths.settings(), &self.settings);
                }
            }
            "speakFail" => {
                let msg = if cfg!(target_os = "linux") {
                    "La lecture à voix haute a besoin d'une voix : installe-la avec « sudo apt install espeak-ng », puis réessaie."
                } else {
                    "La lecture à voix haute n'est pas disponible : aucune voix de synthèse n'est installée dans Windows."
                };
                self.info("reader", msg);
                self.tts_native = speech::available();
            }
            "say" => {
                // voix de l'appareil (la page n'en a pas pour cette langue)
                let n = m["i"].as_u64().unwrap_or(0);
                let p = self.proxy.clone();
                self.speaker.say(m["text"].as_str().unwrap_or(""), m["lang"].as_str().unwrap_or("fr"), m["rate"].as_f64().unwrap_or(1.0), move |ok| {
                    let _ = p.send_event(Ev::Said(id, n, ok));
                });
            }
            "sayStop" => self.speaker.stop(),
            "laterSave" => {
                if self.tabs[i].private {
                    self.info("later", "En navigation privée, rien n'est gardé sur le PC.");
                    return;
                }
                match rustngo::later::from_page(&m["article"], now_ms()) {
                    Some(a) if self.later.add(&self.later_dir(), &a) => {
                        self.save_later();
                        self.info("later", "Article gardé : il se lit même sans connexion, depuis Favoris › À lire plus tard.");
                        if self.panel_kind == "bookmarks" {
                            self.panel_dirty = true;
                        }
                    }
                    Some(_) => self.info("later", "L'article n'a pas pu être enregistré sur le disque."),
                    None => self.info("later", "Pas d'article à garder sur cette page."),
                }
            }
            _ => {}
        }
    }

    // -------------------------------------------------------------- Mode lecture

    /// F9 : chapitre de scans → seulement les pages, en plein écran ; sinon, mode lecture d'article.
    fn toggle_reader(&mut self) {
        let i = self.active;
        let Some(t) = self.tabs.get_mut(i) else { return };
        if t.reader {
            self.reader_off(i);
            return;
        }
        if t.chapter.is_some() {
            t.reader = true;
            if let Some(wv) = &t.wv {
                let p = self.proxy.clone();
                let id = t.id;
                wv2::exec(&wv.webview(), "window.__rngPage?window.__rngPage.reader(true):false", move |res| {
                    if res.as_deref() != Some("true") {
                        let _ = p.send_event(Ev::Action(format!("readerFail{id}")));
                    }
                });
            }
            if !self.fs_user {
                self.fs_user = true;
                self.reader_fs = true;
                self.apply_fullscreen();
            }
            self.ui_dirty = true;
        } else {
            self.article_reader(i);
        }
    }

    fn reader_off(&mut self, i: usize) {
        let Some(t) = self.tabs.get_mut(i) else { return };
        if !t.reader {
            return;
        }
        t.reader = false;
        let id = t.id;
        if let Some(wv) = &t.wv {
            wv2::exec_quiet(&wv.webview(), "window.__rngPage&&window.__rngPage.reader(false)");
        }
        self.timers.retain(|(_, x)| *x != Timer::ReaderOff(id));
        if i == self.active && self.reader_fs && self.fs_user && !self.fs_page {
            self.fs_user = false;
            self.apply_fullscreen();
        }
        self.reader_fs = false;
        self.ui_dirty = true;
    }

    /// Le site est-il assombri ? (listes du site, puis réglage général ; « comme Windows » : thème de Windows)
    fn dark_for(&self, host: &str) -> bool {
        self.shared.dark_for(host)
    }

    /// Réglages du mode sombre recopiés pour les onglets ; sous Windows, chaque onglet ouvert suit tout de suite.
    fn sync_dark(&self) {
        let s = &self.settings;
        *self.shared.dark.borrow_mut() = (s.dark_mode.clone(), s.dark_on.clone(), s.dark_off.clone());
        #[cfg(windows)]
        for t in &self.tabs {
            if let Some(wv) = &t.wv {
                let host = host_of(&t.url);
                wv2::set_auto_dark(&wv.webview(), t.url.starts_with("http") && !host.is_empty() && self.dark_for(&host));
            }
        }
    }

    /// Sélection et copie du texte débloquées sur ce site ?
    fn copy_for(&self, host: &str) -> bool {
        self.settings.copy_sites.iter().any(|p| host_matches(host, p))
    }

    fn set_copy_site(&mut self, host: &str, on: bool) {
        let mut l = self.settings.copy_sites.clone();
        l.retain(|p| !host_matches(host, p));
        if on {
            l.push(host.to_string());
        }
        self.set_setting("copy_sites", json!(l));
        if self.panel_kind == "shield" {
            self.panel_dirty = true;
        }
    }

    fn set_dark_site(&mut self, host: &str, on: bool) {
        let mut a = self.settings.dark_on.clone();
        let mut b = self.settings.dark_off.clone();
        a.retain(|p| !host_matches(host, p));
        b.retain(|p| !host_matches(host, p));
        // seulement l'exception au réglage général est retenue
        let general = match self.settings.dark_mode.as_str() {
            "on" => true,
            "auto" => sys::windows_dark(),
            _ => false,
        };
        if on != general {
            if on { a.push(host.to_string()) } else { b.push(host.to_string()) }
        }
        self.set_setting("dark_on", json!(a));
        self.set_setting("dark_off", json!(b));
        if self.panel_kind == "shield" {
            self.panel_dirty = true;
        }
    }

    /// Script du mode lecture des articles (Readability compris), avec ses réglages.
    fn article_script(&self, mode: &str) -> String {
        let cfg = json!({"n": self.page_nonce, "prefs": self.settings.reader_prefs, "mode": mode, "native": self.tts_native});
        bridge(rustngo::i18n::localize_script(&ARTICLE_JS.replace("// __READABILITY__", READABILITY_JS).replace("__ARTCFG__", &cfg.to_string())))
    }

    /// Mode lecture d'un article (texte seul, mis en page pour la lecture) ; `speak` : le lire à voix haute.
    fn article_reader(&mut self, i: usize) {
        self.run_article(i, "read");
    }

    fn run_article(&mut self, i: usize, mode: &str) {
        let Some(t) = self.tabs.get(i) else { return };
        let Some(wv) = &t.wv else { return };
        if !t.url.starts_with("http") && !t.url.starts_with("file:") {
            return;
        }
        let p = self.proxy.clone();
        let id = t.id;
        let speak = mode == "speak";
        let mode_keep = mode == "keep";
        wv2::exec(&wv.webview(), &self.article_script(mode), move |res| {
            let a = match res.as_deref() {
                Some("true") if mode_keep => String::new(),
                _ if mode_keep => "keepNothing".to_string(),
                Some("true") => format!("articleOn{id}"),
                _ if speak => "speakNothing".to_string(),
                _ => "articleNothing".to_string(),
            };
            if !a.is_empty() {
                let _ = p.send_event(Ev::Action(a));
            }
        });
    }

    /// Message court dans la barre (avec seulement « Fermer »).
    /// Première page affichée : le mode d'affichage de ce lancement marche. S'il remplaçait celui des
    /// paramètres (lancement précédent arrêté avant la première page), il est gardé et annoncé.
    fn display_ok(&mut self) {
        let Some(mode) = self.display_trial.take() else { return };
        let _ = std::fs::remove_file(self.paths.data.join(DISPLAY_MARK));
        let chosen = if self.settings.linux_display.is_empty() { "auto" } else { self.settings.linux_display.as_str() };
        if mode != chosen {
            debug_log(&self.paths, &format!("affichage : le mode « {mode} » marche, il remplace « {chosen} »"));
            self.settings.linux_display = mode;
            let _ = save_json(&self.paths.settings(), &self.settings);
            let text = rustngo::i18n::tr("Le lancement précédent n'a pas pu afficher de page : RustNgo passe à un affichage plus sûr. Tu peux le changer dans Paramètres > Performances.");
            self.info("display", &text);
        }
    }

    fn info(&mut self, kind: &str, text: &str) {
        self.notice = Some(Notice { kind: kind.into(), text: text.into(), allow: String::new(), always: String::new(), deny: "Fermer".into(), good: false, data: String::new() });
        self.layout();
        self.ui_dirty = true;
    }

    // -------------------------------------------------------------- Bibliothèque de scans

    /// Suivre (ou ne plus suivre) la série du chapitre affiché.
    fn toggle_follow(&mut self) {
        let Some(c) = self.tabs.get(self.active).and_then(|t| if t.private { None } else { t.chapter.clone() }) else { return };
        if self.library.is_followed(&c.series) {
            self.library.unfollow(&c.series);
        } else {
            self.library.follow(&c);
            // première vérification bientôt : la liste des chapitres parus
            self.lib_queue.push_back(c.series.clone());
            if self.lib_check.is_none() && !self.timers.iter().any(|(_, t)| *t == Timer::LibNext) {
                self.timers.push((Instant::now() + Duration::from_secs(5), Timer::LibNext));
            }
        }
        let _ = save_json(&self.paths.library(), &self.library);
        self.ui_dirty = true;
        if self.panel_kind == "library" {
            self.panel_dirty = true;
        }
    }

    /// Toutes les 20 s : lance la vérification des séries qui en ont besoin (une à la fois).
    fn lib_tick(&mut self) {
        if !self.settings.feature("library") || self.lib_check.is_some() || self.born.elapsed() < Duration::from_secs(60) || self.timers.iter().any(|(_, t)| *t == Timer::LibNext) {
            return;
        }
        if self.lib_queue.is_empty() {
            self.lib_queue = self.library.due(now_ms()).into();
        }
        if !self.lib_queue.is_empty() {
            self.lib_next();
        }
    }

    fn lib_next(&mut self) {
        self.lib_check = None;
        while let Some(series) = self.lib_queue.pop_front() {
            let Some(f) = self.library.get(&series) else { continue };
            let url = f.series_url.clone();
            if !url.starts_with("http") {
                continue;
            }
            let p = self.proxy.clone();
            let s2 = series.clone();
            let wv = new_builder()
                .with_environment(self.env.clone())
                .with_visible(false)
                .with_bounds(rect(0.0, 0.0, 1000.0, 800.0))
                .with_url(&url)
                .with_on_page_load_handler(move |e, _| {
                    if matches!(e, PageLoadEvent::Finished) {
                        let _ = p.send_event(Ev::LibLoaded(s2.clone()));
                    }
                })
                .build_child(&self.window);
            let Ok(wv) = wv else { continue };
            let core = wv.webview();
            wv2::set_muted(&core, true);
            // ni images, ni vidéos, ni polices : seulement la liste des chapitres
            let _ = wv2::on_resource(&core, wv.environment(), true, |_, kind, _| match kind {
                "image" | "media" | "font" => wv2::Verdict::Block,
                _ => wv2::Verdict::Allow,
            });
            self.lib_status = format!("Vérification : {}", f.name);
            self.lib_check = Some(LibCheck { series: series.clone(), _wv: wv });
            self.timers.push((Instant::now() + Duration::from_secs(40), Timer::LibTimeout(series)));
            if self.panel_kind == "library" {
                self.panel_dirty = true;
            }
            return;
        }
        self.lib_status.clear();
        if self.panel_kind == "library" {
            self.panel_dirty = true;
        }
    }

    fn lib_collect(&mut self, series: String) {
        let Some(c) = &self.lib_check else { return };
        if c.series != series {
            return;
        }
        let p = self.proxy.clone();
        let js = "JSON.stringify([...document.querySelectorAll('a[href]')].slice(0,5000).map(a=>[a.href,(a.innerText||a.title||'').trim().slice(0,100)]))";
        wv2::exec(&c._wv.webview(), js, move |res| {
            let _ = p.send_event(Ev::LibLinks(series, res));
        });
    }

    fn lib_links(&mut self, series: String, res: Option<String>) {
        if self.lib_check.as_ref().map(|c| c.series != series).unwrap_or(true) {
            return;
        }
        self.timers.retain(|(_, t)| *t != Timer::LibTimeout(series.clone()) && *t != Timer::LibCollect(series.clone()));
        let links: Vec<(String, String)> = res
            .and_then(|r| serde_json::from_str::<String>(&r).ok())
            .and_then(|inner| serde_json::from_str::<Vec<(String, String)>>(&inner).ok())
            .unwrap_or_default();
        let fresh = self.library.apply_check(&series, &links, now_ms());
        let _ = save_json(&self.paths.library(), &self.library);
        if !fresh.is_empty() {
            if let Some(f) = self.library.get(&series) {
                let (text, data) = if fresh.len() == 1 {
                    (format!("Nouveau chapitre de {} : chapitre {}", f.name, fmt_num(fresh[0].0)), f.next_url())
                } else {
                    (format!("{} nouveaux chapitres de {} (jusqu'au {})", fresh.len(), f.name, fmt_num(fresh[fresh.len() - 1].0)), f.next_url())
                };
                // plusieurs séries à la fois : un seul avis, qui renvoie à la bibliothèque
                let merged = self.notice.as_ref().map(|n| n.kind == "chapter").unwrap_or(false);
                self.notice = Some(if merged {
                    Notice { kind: "chapter".into(), text: "Nouveaux chapitres dans tes séries suivies".into(), allow: "Voir la bibliothèque".into(), always: String::new(), deny: "Fermer".into(), good: true, data: String::new() }
                } else {
                    Notice { kind: "chapter".into(), text, allow: "Lire".into(), always: "Bibliothèque".into(), deny: "Fermer".into(), good: true, data }
                });
                self.layout();
            }
        }
        self.lib_check = None;
        self.timers.push((Instant::now() + Duration::from_secs(4), Timer::LibNext));
        self.ui_dirty = true;
        if self.panel_kind == "library" {
            self.panel_dirty = true;
        }
    }

    fn on_timer(&mut self, t: Timer) {
        match t {
            Timer::LibCollect(series) => self.lib_collect(series),
            Timer::LibTimeout(series) => {
                if self.lib_check.as_ref().map(|c| c.series == series).unwrap_or(false) {
                    if let Some(f) = self.library.items.iter_mut().find(|f| f.series == series) {
                        f.checked = now_ms();
                        f.problem = "La page de la série n'a pas répondu".into();
                    }
                    let _ = save_json(&self.paths.library(), &self.library);
                    self.lib_check = None;
                    self.timers.push((Instant::now() + Duration::from_secs(4), Timer::LibNext));
                }
            }
            Timer::LibNext => self.lib_next(),
            Timer::Banc => self.banc_tick(),
            Timer::DisplayOk => self.display_ok(),
            Timer::Capture(id, params) => {
                if let Some(wv) = self.idx_of(id).and_then(|i| self.tabs[i].wv.as_ref()) {
                    let p = self.proxy.clone();
                    wv2::cdp(&wv.webview(), "Page.captureScreenshot", &params, move |res| {
                        let _ = p.send_event(Ev::Shot(id, res));
                    });
                }
            }
            Timer::ReaderOff(id) => {
                if let Some(i) = self.idx_of(id) {
                    if self.tabs[i].chapter.is_none() {
                        self.reader_off(i);
                    }
                }
            }
        }
    }

    /// Fermeture demandée (croix de la fenêtre, Alt+F4) : vrai si RustNgo peut quitter tout de suite.
    /// Des téléchargements en cours : on demande d'abord (une fermeture les arrêterait).
    fn close_requested(&mut self) -> bool {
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
            return false;
        }
        true
    }

    // -------------------------------------------------------------- Mises à jour depuis GitHub

    /// Cherche une version plus récente publiée sur GitHub ; si elle existe, la télécharge, vérifie son
    /// empreinte et la prépare (« RustNgo.new.exe ») : l'avis « Redémarrer » s'affiche ensuite.
    fn check_updates(&mut self, manual: bool) {
        if self.upd_busy {
            return;
        }
        self.upd_busy = true;
        self.upd_last = Some(Instant::now());
        let p = self.proxy.clone();
        let _ = std::thread::Builder::new().name("mise-a-jour".into()).spawn(move || {
            let r = (|| -> Result<Option<String>, String> {
                use rustngo::update::*;
                let current = parse_version(env!("CARGO_PKG_VERSION"));
                let api = api_url(env!("CARGO_PKG_REPOSITORY")).ok_or("dépôt inconnu")?;
                let ua = format!("RustNgo/{}", env!("CARGO_PKG_VERSION"));
                let hd: &[(&str, &str)] = &[("User-Agent", &ua), ("Accept", "application/vnd.github+json")];
                let (code, body) = sys::http_get_public(&api, hd, 1 << 20)?;
                if code == 404 {
                    return Ok(None); // aucune version publiée pour l'instant
                }
                if code != 200 {
                    return Err(format!("GitHub a répondu {code}"));
                }
                let Some(rel) = parse_release(&String::from_utf8_lossy(&body)) else { return Ok(None) };
                if Some(rel.version) <= current {
                    return Ok(None);
                }
                download_release(&rel, false)?;
                Ok(Some(rel.tag))
            })();
            let _ = p.send_event(Ev::Updated(manual, r));
        });
    }

    /// Liste des versions publiées sur GitHub (pour en choisir une, y compris plus ancienne).
    fn list_versions(&mut self) {
        if self.versions_busy {
            return;
        }
        self.versions_busy = true;
        let p = self.proxy.clone();
        let _ = std::thread::Builder::new().name("versions".into()).spawn(move || {
            let r = (|| -> Result<Vec<rustngo::update::Listed>, String> {
                let url = rustngo::update::list_url(env!("CARGO_PKG_REPOSITORY")).ok_or("dépôt inconnu")?;
                let ua = format!("RustNgo/{}", env!("CARGO_PKG_VERSION"));
                let (code, body) = sys::http_get_public(&url, &[("User-Agent", &ua), ("Accept", "application/vnd.github+json")], 4 << 20)?;
                if code != 200 {
                    return Err(format!("GitHub a répondu {code}"));
                }
                Ok(rustngo::update::parse_releases(&String::from_utf8_lossy(&body)))
            })();
            let _ = p.send_event(Ev::Versions(r));
        });
        if self.panel_kind == "settings" {
            self.panel_dirty = true;
        }
    }

    /// Installe la version choisie dans la liste (plus récente ou plus ancienne) ; prête au redémarrage.
    fn install_version(&mut self, tag: &str) {
        let Some(Ok(list)) = &self.versions else { return };
        let Some(v) = list.iter().find(|v| v.tag == tag).cloned() else { return };
        if self.upd_busy {
            return;
        }
        self.upd_busy = true;
        self.installing = v.tag.clone();
        let older = rustngo::update::parse_version(env!("CARGO_PKG_VERSION")).map(|c| v.version < c).unwrap_or(false);
        let p = self.proxy.clone();
        let _ = std::thread::Builder::new().name("version".into()).spawn(move || {
            let r = download_release(&v.release, older).map(|_| v.tag.clone());
            let _ = p.send_event(Ev::VersionReady(v.tag, older, r));
        });
        if self.panel_kind == "settings" {
            self.panel_dirty = true;
        }
    }

    // -------------------------------------------------------------- Sauvegarde complète

    fn backup_export(&mut self, with_history: bool) {
        let mut settings = self.settings.clone();
        settings.seen_version.clear();
        let mut session = Session::default();
        for t in self.tabs.iter().filter(|t| !t.private && t.url.starts_with("http")) {
            session.tabs.push(SessionTab { url: t.url.clone(), title: t.title.clone(), pinned: t.pinned, group: t.group });
        }
        session.groups = self.groups.clone();
        let scans = self.scans_mem.lock().ok().and_then(|m| serde_json::to_value(&*m).ok());
        let b = json!({
            "format": rustngo::backup::FORMAT, "version": 1, "app": env!("CARGO_PKG_VERSION"), "created": now_ms(),
            "settings": settings, "bookmarks": self.bookmarks.items,
            "history": if with_history { serde_json::to_value(&self.history.entries).unwrap_or_default() } else { json!([]) },
            "library": self.library, "reading": self.reading, "session": session, "scans": scans,
        });
        let name = format!("Sauvegarde RustNgo {}.json", sys::local_stamp());
        let dir = sys::downloads_dir();
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(&name);
        match std::fs::write(&path, serde_json::to_string_pretty(&b).unwrap_or_default()) {
            Ok(()) => {
                self.notice = Some(Notice {
                    kind: "backup".into(),
                    text: format!("Sauvegarde enregistrée dans Téléchargements : {name}"),
                    allow: "Afficher dans le dossier".into(),
                    always: String::new(),
                    deny: "Fermer".into(),
                    good: true,
                    data: path.to_string_lossy().to_string(),
                });
                self.layout();
                self.ui_dirty = true;
            }
            Err(e) => self.info("backup", &format!("La sauvegarde n'a pas pu être enregistrée ({e}).")),
        }
    }

    fn backup_import(&mut self) {
        #[cfg(windows)]
        use tao::platform::windows::WindowExtWindows;
        let Some(path) = sys::pick_file(self.window.hwnd(), &rustngo::i18n::tr("Restaurer une sauvegarde RustNgo"), &[(&rustngo::i18n::tr("Sauvegarde RustNgo"), "*.json")]) else { return };
        let text = match std::fs::metadata(&path).map(|m| m.len()) {
            Ok(n) if n < 300 << 20 => std::fs::read_to_string(&path).unwrap_or_default(),
            _ => String::new(),
        };
        let b = match rustngo::backup::parse(&text) {
            Ok(b) => b,
            Err(e) => return self.info("backup", &format!("Restauration impossible : {e}.")),
        };
        let mut r = rustngo::backup::Restored::default();
        if let Some(mut st) = b.settings {
            // chaque réglage passe par le même chemin qu'un changement fait à la main (effets appliqués)
            st.seen_version = self.settings.seen_version.clone();
            if let Ok(Value::Object(map)) = serde_json::to_value(&st) {
                let cur = serde_json::to_value(&self.settings).unwrap_or_default();
                for (k, v) in map {
                    if cur.get(&k) != Some(&v) {
                        self.set_setting(&k, v);
                    }
                }
            }
            r.settings = true;
        }
        r.bookmarks = self.bookmarks.merge(b.bookmarks);
        self.bookmarks.save(&self.paths.bookmarks());
        if !b.history.is_empty() && self.settings.history_days != 0 {
            r.history = self.history.merge(b.history, self.settings.history_days, now_ms());
            self.history.save(&self.paths.history(), self.settings.history_days);
        }
        if let Some(lib) = b.library {
            r.series = rustngo::backup::merge_library(&mut self.library, lib);
            let _ = save_json(&self.paths.library(), &self.library);
        }
        if let Some(rd) = b.reading {
            r.reading = rustngo::backup::merge_reading(&mut self.reading, rd);
            let _ = save_json(&self.paths.reading(), &self.reading);
        }
        if let Some(Ok(other)) = b.scans.map(serde_json::from_value::<rustngo::scans::Memory>) {
            if let Ok(mut m) = self.scans_mem.lock() {
                for (k, v) in other.series {
                    m.series.entry(k).or_insert(v);
                }
                let _ = save_json(&self.paths.scans(), &*m);
            }
        }
        self.notice = Some(Notice { kind: "backup".into(), text: format!("Sauvegarde restaurée : {}.", r.summary()), allow: String::new(), always: String::new(), deny: "Fermer".into(), good: true, data: String::new() });
        self.layout();
        self.ui_dirty = true;
        self.panel_dirty = true;
    }

    // -------------------------------------------------------------- Mode économie et thème

    fn eco_active(&self) -> bool {
        match self.settings.eco_mode.as_str() {
            "on" => true,
            "battery" => self.on_battery,
            _ => false,
        }
    }

    /// Fond de la page Nouvel onglet (valeur CSS), selon le réglage.
    fn newtab_background(&self) -> String {
        match self.settings.newtab_bg.as_str() {
            "aurore" => "linear-gradient(135deg,#1e3a8a,#7c3aed 55%,#db2777)".into(),
            "ocean" => "linear-gradient(160deg,#0f766e,#0369a1 60%,#1e3a8a)".into(),
            "foret" => "linear-gradient(160deg,#14532d,#3f6212 55%,#a16207)".into(),
            "crepuscule" => "linear-gradient(170deg,#7c2d12,#c2410c 40%,#facc15)".into(),
            "ardoise" => "linear-gradient(160deg,#0f172a,#334155)".into(),
            "image" => std::fs::read(self.paths.newtab_image())
                .ok()
                .filter(|b| b.len() < 1_800_000)
                .map(|b| format!("center/cover no-repeat url(data:image/jpeg;base64,{})", rustngo::scans::b64_encode(&b)))
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Couleur d'accent dans la barre, le panneau et la liste de suggestions.
    fn push_accent(&self) {
        let a = &self.settings.accent;
        let ok = a.len() == 7 && a.starts_with('#') && a[1..].chars().all(|c| c.is_ascii_hexdigit());
        let js = format!("window.ACC&&ACC({})", json!(if ok { a.as_str() } else { "" }));
        let _ = self.toolbar.evaluate_script(&js);
        for wv in [&self.sidebar, &self.panel, &self.suggest].into_iter().flatten() {
            let _ = wv.evaluate_script(&js);
        }
        for t in self.tabs.iter().filter(|t| t.url == REGLAGES) {
            if let Some(wv) = &t.wv {
                let _ = wv.evaluate_script(&js);
            }
        }
    }

    /// Image choisie pour le fond de la page Nouvel onglet : réduite et gardée dans les données de RustNgo.
    fn pick_newtab_image(&mut self) {
        #[cfg(windows)]
        use tao::platform::windows::WindowExtWindows;
        let Some(path) = sys::pick_file(self.window.hwnd(), &rustngo::i18n::tr("Image de fond de la page Nouvel onglet"), &[("Images", "*.jpg;*.jpeg;*.png;*.webp;*.bmp;*.gif")]) else { return };
        let Ok(bytes) = std::fs::read(&path) else { return };
        match sys::reencode_jpeg(&bytes, 1920, 1200) {
            Some(jpg) if jpg.len() < 1_800_000 => {
                let _ = std::fs::write(self.paths.newtab_image(), jpg);
                self.set_setting("newtab_bg", json!("image"));
                self.refresh_newtabs();
            }
            _ => self.info("theme", "Cette image n'a pas pu être utilisée (format non pris en charge ?)."),
        }
    }

    /// Pages Nouvel onglet ouvertes : redessinées avec le nouveau fond ou la nouvelle couleur.
    fn refresh_newtabs(&self) {
        let html = self.newtab_html();
        for t in &self.tabs {
            if t.url == NEWTAB {
                if let Some(wv) = &t.wv {
                    let _ = wv.load_html(&html);
                }
            }
        }
    }

    // -------------------------------------------------------------- Vidéo flottante

    /// La page (déjà préparée : sa vidéo remplit l'écran) passe dans une petite fenêtre au premier plan.
    fn open_pip_window(&mut self, id: u32, target: &tao::event_loop::EventLoopWindowTarget<Ev>) {
        #[cfg(windows)]
        use tao::platform::windows::WindowExtWindows;
        let Some(i) = self.idx_of(id) else { return };
        if self.tabs[i].wv.is_none() {
            return;
        }
        let (w, h) = (480.0, 270.0);
        let mut b = WindowBuilder::new()
            .with_title(&rustngo::i18n::trf("{} — vidéo flottante", &[&if self.tabs[i].title.is_empty() { "RustNgo".to_string() } else { self.tabs[i].title.clone() }]))
            .with_inner_size(LogicalSize::new(w, h))
            .with_min_inner_size(LogicalSize::new(240.0, 135.0))
            .with_always_on_top(true)
            .with_window_icon(Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64).ok());
        // en bas à droite de l'écran de RustNgo, au-dessus de la barre des tâches
        if let Some(mon) = self.window.current_monitor() {
            let sf = mon.scale_factor();
            let (mp, ms) = (mon.position(), mon.size());
            let x = mp.x + ms.width as i32 - ((w + 24.0) * sf) as i32;
            let y = mp.y + ms.height as i32 - ((h + 90.0) * sf) as i32;
            b = b.with_position(tao::dpi::PhysicalPosition::new(x, y));
        }
        let Ok(win) = b.build(target) else {
            if let Some(wv) = &self.tabs[i].wv {
                wv2::exec_quiet(&wv.webview(), "window.__rngPage&&window.__rngPage.pip(false)");
            }
            return;
        };
        if let Some(wv) = &self.tabs[i].wv {
            #[cfg(windows)]
            let _ = wv.reparent(win.hwnd());
            #[cfg(target_os = "linux")]
            if let Some(area) = gtk_area(&win) {
                let _ = wv.reparent(&area);
            }
            let _ = wv.set_bounds(rect(0.0, 0.0, w, h));
            let _ = wv.set_visible(true);
        }
        self.pip = Some(Pip { tab: id, window: win });
        // la fenêtre principale montre un autre onglet (le plus récemment vu)
        if i == self.active {
            let other = self.tabs.iter().enumerate().filter(|(k, _)| *k != i).max_by_key(|(_, t)| t.last_active).map(|(k, _)| k);
            match other {
                Some(k) => self.show_tab(k),
                None => self.open_tab(NEWTAB, false, true, false),
            }
        }
        self.ui_dirty = true;
    }

    fn pip_layout(&self) {
        let Some(p) = &self.pip else { return };
        let s = p.window.inner_size().to_logical::<f64>(p.window.scale_factor());
        if let Some(wv) = self.idx_of(p.tab).and_then(|i| self.tabs[i].wv.as_ref()) {
            let _ = wv.set_bounds(rect(0.0, 0.0, s.width, s.height));
        }
    }

    /// Fin de la vidéo flottante : la page retourne dans son onglet (la vidéo continue).
    fn end_pip(&mut self) {
        #[cfg(windows)]
        use tao::platform::windows::WindowExtWindows;
        let Some(p) = self.pip.take() else { return };
        if let Some(i) = self.idx_of(p.tab) {
            let cr = self.content_rect();
            if let Some(wv) = &self.tabs[i].wv {
                #[cfg(windows)]
                let _ = wv.reparent(self.window.hwnd());
                #[cfg(target_os = "linux")]
                if let Some(area) = AREA.with(|a| a.borrow().clone()) {
                    let _ = wv.reparent(&area);
                }
                wv2::exec_quiet(&wv.webview(), "window.__rngPage&&window.__rngPage.pip(false)");
                let _ = wv.set_bounds(cr);
                let _ = wv.set_visible(i == self.active);
            }
        }
        drop(p.window);
        self.ui_dirty = true;
    }

    fn pip_tab(&self) -> Option<u32> {
        self.pip.as_ref().map(|p| p.tab)
    }

    // -------------------------------------------------------------- Capture de page

    fn screenshot_menu(&mut self) {
        use sys::MenuItem as M;
        let items = [M::new(1, "Toute la page"), M::new(2, "La partie visible"), M::new(3, "Une zone à choisir…")];
        let (w, _) = self.client_size();
        let top = self.top_height();
        let choice = self.popup(&items, (w - 300.0).max(0.0), top, false);
        match choice {
            1 => self.capture("full"),
            2 => self.capture("visible"),
            3 => self.capture("zone"),
            _ => {}
        }
    }

    fn capture(&mut self, kind: &str) {
        let Some(t) = self.tabs.get(self.active) else { return };
        let Some(wv) = &t.wv else { return };
        let core = wv.webview();
        let id = t.id;
        let p = self.proxy.clone();
        match kind {
            "visible" => wv2::cdp(&core, "Page.captureScreenshot", r#"{"format":"png","fromSurface":true}"#, move |res| {
                let _ = p.send_event(Ev::Shot(id, res));
            }),
            "full" => wv2::cdp(&core, "Page.getLayoutMetrics", "{}", move |res| {
                let _ = p.send_event(Ev::ShotMetrics(id, res));
            }),
            _ => wv2::exec_quiet(&core, "window.__rngPage&&window.__rngPage.zone()"),
        }
    }

    /// Page entière : sa taille connue, on capture au-delà de ce qui est affiché (16 000 pixels de haut au plus).
    fn capture_full(&mut self, id: u32, res: Option<String>) {
        let Some(m) = res.and_then(|r| serde_json::from_str::<Value>(&r).ok()) else { return };
        let size = if m["cssContentSize"].is_object() { &m["cssContentSize"] } else { &m["contentSize"] };
        let w = size["width"].as_f64().unwrap_or(0.0).clamp(1.0, 4096.0);
        let h = size["height"].as_f64().unwrap_or(0.0).clamp(1.0, 16000.0);
        let params = json!({"format": "png", "captureBeyondViewport": true, "fromSurface": true, "clip": {"x": 0, "y": 0, "width": w, "height": h, "scale": 1}});
        if let Some(wv) = self.idx_of(id).and_then(|i| self.tabs[i].wv.as_ref()) {
            let p = self.proxy.clone();
            wv2::cdp(&wv.webview(), "Page.captureScreenshot", &params.to_string(), move |res| {
                let _ = p.send_event(Ev::Shot(id, res));
            });
        }
    }

    /// Capture reçue : enregistrée dans Téléchargements, avis pour l'ouvrir ou la copier.
    fn shot_done(&mut self, id: u32, res: Option<String>) {
        let data = res.and_then(|r| serde_json::from_str::<Value>(&r).ok()).and_then(|m| m["data"].as_str().and_then(rustngo::scans::b64));
        let Some(png) = data else {
            self.info("shot", "La capture n'a pas pu être faite sur cette page.");
            return;
        };
        let host = self.idx_of(id).map(|i| host_of(&self.tabs[i].url)).unwrap_or_default();
        let host: String = host.chars().filter(|c| c.is_alphanumeric() || *c == '.' || *c == '-').collect();
        let name = format!("Capture {} {}.png", if host.is_empty() { "RustNgo" } else { &host }, sys::local_stamp());
        let dir = sys::downloads_dir();
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(&name);
        if std::fs::write(&path, &png).is_err() {
            self.info("shot", "La capture n'a pas pu être enregistrée dans Téléchargements.");
            return;
        }
        self.notice = Some(Notice {
            kind: "shot".into(),
            text: format!("Capture enregistrée dans Téléchargements : {name}"),
            allow: "Ouvrir".into(),
            always: "Copier l'image".into(),
            deny: "Fermer".into(),
            good: true,
            data: path.to_string_lossy().to_string(),
        });
        self.layout();
        self.ui_dirty = true;
    }

    /// L'avis simple est-il celui affiché (aucun avis plus important) ?
    fn notice_shown(&self) -> bool {
        self.notice.is_some()
            && self.claude.pending.is_empty()
            && self.quit_notice.is_none()
            && self.sec_warning().is_none()
            && self.vols_notice.is_none()
            && self.maj_notice.is_none()
            && self.restart_notice.is_none()
            && self.dl_notice.is_none()
    }

    fn on_notice_answer(&mut self, answer: &str) {
        let Some(n) = self.notice.take() else { return };
        match (n.kind.as_str(), answer) {
            ("chapter", "allow") if !n.data.is_empty() => self.navigate(&n.data, true),
            ("shot", "allow") => sys::open_path(&n.data),
            ("backup", "allow") if !n.data.is_empty() => sys::show_in_folder(&n.data),
            ("version", "allow") => self.restart_requested = true,
            ("shot", "always") => {
                // décodage et copie hors du fil de l'interface (une page entière peut être grande)
                let p = self.proxy.clone();
                let path = n.data.clone();
                let _ = std::thread::Builder::new().name("copie".into()).spawn(move || {
                    let ok = std::fs::read(&path)
                        .ok()
                        .and_then(|png| ocr::decode(&png).ok().map(|d| sys::set_clipboard_image(d.w, d.h, &d.px, &png)))
                        .unwrap_or(false);
                    let _ = p.send_event(Ev::Action(if ok { "shotCopied".into() } else { "shotCopyFail".into() }));
                });
            }
            ("chapter", "allow") | ("chapter", "always") => {
                if !(self.panel.is_some() && self.panel_kind == "library") {
                    self.toggle_panel("library");
                }
            }
            _ => {}
        }
        self.layout();
        self.ui_dirty = true;
    }

    fn build_webview(&self, tab: &Tab, visible: bool) -> Option<WebView> {
        let id = tab.id;
        let private = tab.private;
        let (p1, p2, p3, p4) = (self.proxy.clone(), self.proxy.clone(), self.proxy.clone(), self.proxy.clone());
        let sh = self.shared.clone();
        let ts_nw = tab.ts.clone();
        #[cfg(windows)]
        let mut own_ctx = WebContext::new(Some(self.paths.webview()));
        #[cfg(target_os = "linux")]
        let own_ctx = ();
        #[cfg(target_os = "linux")]
        let builder = {
            let _ = own_ctx;
            new_builder()
        };
        #[cfg(windows)]
        let builder = if self.own_env {
            use wry::WebViewBuilderExtWindows;
            WebViewBuilder::new_with_web_context(&mut own_ctx).with_additional_browser_args(self.browser_args.clone()).with_browser_extensions_enabled(self.ext_env)
        } else {
            new_builder().with_environment(self.env.clone())
        };
        // banc d'essai : relevé des erreurs JavaScript et des tâches longues, avant les scripts du site
        let builder = if self.banc.is_some() { builder.with_initialization_script(banc::INIT_JS) } else { builder };
        let wv = builder
            .with_incognito(private)
            .with_bounds(self.content_rect())
            .with_visible(visible)
            .with_devtools(true)
            .with_initialization_script(filters::early_script(self.settings.adblock_enabled, &self.settings.adblock_allowlist))
            .with_initialization_script(self.perf_script(private))
            .with_initialization_script(tr_script(&self.tr_nonce, self.settings.subs_fr))
            .with_initialization_script(self.page_script())
            .with_document_title_changed_handler(move |t| {
                let _ = p1.send_event(Ev::Title(id, t));
            })
            .with_on_page_load_handler(move |e, url| {
                let _ = p2.send_event(Ev::Load(id, matches!(e, PageLoadEvent::Started), url));
            })
            .with_new_window_req_handler(move |url, features| {
                let opener = ts_nw.top.borrow().clone();
                if sh.is_ad_popup(&url, &opener) {
                    let site = proxy::site_of(&host_of(&url));
                    sh.stats.borrow_mut().add(&today(), rustngo::stats::Kind::Popup, 1, (!private).then_some(site.as_str()));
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
            .build_child(&self.window);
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
                ts.script_gen.set(ts.script_gen.get().wrapping_add(1));
                #[cfg(target_os = "linux")]
                if uri.starts_with("http") {
                    wv2::set_site_blocking(sender, sh.active_for(&uri));
                }
                // mode sombre de Chromium, réglé avant que la page s'affiche (les pages internes ont leur thème)
                #[cfg(windows)]
                {
                    let host = host_of(&uri);
                    wv2::set_auto_dark(sender, uri.starts_with("http") && !host.is_empty() && sh.dark_for(&host));
                }
                if !sh.active_for(&uri) {
                    return;
                }
                let mut js = String::new();
                ts.bare.set(!sh.engine_full.get() && uri.starts_with("http"));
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
                ts.scriptlet_bytes.set(js.len());
                if std::env::var_os("RUSTNGO_DEBUG_SCRIPTLETS").is_some() {
                    eprintln!("scriptlets {uri} : {} octets, listes {}", js.len(), sh.engine_full.get());
                }
                if js.is_empty() {
                    return;
                }
                let ts2 = ts.clone();
                let gen = ts.script_gen.get();
                let wv = sender.clone();
                wv2::add_doc_script(sender, &js, move |sid| {
                    if ts2.script_gen.get() == gen {
                        *ts2.script_id.borrow_mut() = sid;
                    } else if let Some(sid) = sid {
                        // une autre navigation a commencé entre-temps : ce script n'est plus le bon
                        wv2::remove_doc_script(&wv, &sid);
                    }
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
                let site = proxy::site_of(&host);
                sh.stats.borrow_mut().add(&today(), rustngo::stats::Kind::Ad, 1, (!private).then_some(site.as_str()));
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
            wv2::on_zoom(&wv.controller(), move |z| {
                let _ = p.send_event(Ev::Zoom(id, z));
            });
            let p = self.proxy.clone();
            wv2::on_find(&core, move |i, n| {
                let _ = p.send_event(Ev::FindRes(id, i, n));
            });
        }
        {
            let p = self.proxy.clone();
            let sh = self.shared.clone();
            wv2::on_keys(&wv.controller(), move |k| match key_action(&sh, &k) {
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
                        wv2::DlEvent::Crx { url, path } => {
                            let _ = p.send_event(Ev::ExtCrx(url, path, private));
                            return;
                        }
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
        if self.ext_popup.take().is_some() {
            self.ui_dirty = true;
        }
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
        // un onglet d'un groupe replié qu'on affiche déplie son groupe
        if let Some(g) = self.tabs[i].group {
            if let Some(gr) = self.groups.iter_mut().find(|x| x.id == g && x.collapsed) {
                gr.collapsed = false;
                self.session_dirty = true;
            }
        }
        if self.find_open && i != self.active {
            self.close_find();
        }
        // l'onglet de la vidéo flottante qu'on affiche : la vidéo revient dans la fenêtre principale
        if self.pip_tab() == Some(self.tabs[i].id) {
            self.end_pip();
        }
        let pip = self.pip_tab();
        let busy = self.downloading_tabs();
        for (j, t) in self.tabs.iter_mut().enumerate() {
            if j != i && Some(t.id) != pip {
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
        let title = if t.title.is_empty() { rustngo::i18n::tr("Nouvel onglet") } else { t.title.clone() };
        self.window.set_title(&format!("{title} — RustNgo"));
        self.ui_dirty = true;
        if self.panel_kind == "shield" {
            self.panel_dirty = true;
        }
    }

    fn open_tab(&mut self, url: &str, private: bool, activate: bool, after_current: bool) {
        let id = self.alloc_id();
        let mut tab = Tab::new(id, url, "", private);
        let idx = if after_current {
            // ouvert depuis un onglet d'un groupe : il rejoint le groupe, juste après lui
            tab.group = self.tabs.get(self.active).and_then(|t| t.group);
            (self.active + 1).min(self.tabs.len())
        } else {
            self.tabs.len()
        };
        // jamais au milieu des onglets épinglés
        let idx = idx.max(self.tabs.iter().filter(|t| t.pinned).count());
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
        if self.pip_tab() == Some(self.tabs[i].id) {
            self.pip = None; // la petite fenêtre se ferme avec l'onglet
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
            self.closed.push(SessionTab { url: tab.url.clone(), title: tab.title.clone(), pinned: false, group: None });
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
        self.normalize_tabs();
        self.session_dirty = true;
    }

    /// Déplace un onglet à une autre place ; l'onglet actif reste le même. Posé entre deux onglets
    /// d'un même groupe, il le rejoint ; sorti de son groupe, il le quitte. Les épinglés restent à gauche.
    fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() {
            return;
        }
        let pinned_n = self.tabs.iter().filter(|t| t.pinned).count();
        let to = if self.tabs[from].pinned { to.min(pinned_n.saturating_sub(1)) } else { to.max(pinned_n) }.min(self.tabs.len() - 1);
        if from == to {
            return;
        }
        let active = self.tabs.get(self.active).map(|t| t.id);
        let mut t = self.tabs.remove(from);
        if !t.pinned {
            let left = to.checked_sub(1).and_then(|k| self.tabs.get(k)).and_then(|x| x.group);
            let right = self.tabs.get(to).and_then(|x| x.group);
            if left.is_some() && left == right {
                t.group = left;
            } else if t.group.is_some() && t.group != left && t.group != right {
                t.group = None;
            }
        }
        self.tabs.insert(to, t);
        if let Some(i) = active.and_then(|id| self.idx_of(id)) {
            self.active = i;
        }
        self.normalize_tabs();
        self.session_dirty = true;
        self.ui_dirty = true;
    }

    /// Remet les onglets en ordre (épinglés d'abord, groupes d'un seul tenant) et oublie les groupes vides.
    fn normalize_tabs(&mut self) {
        for t in &mut self.tabs {
            if t.pinned {
                t.group = None;
            }
        }
        let pinned: Vec<bool> = self.tabs.iter().map(|t| t.pinned).collect();
        let group: Vec<Option<u32>> = self.tabs.iter().map(|t| t.group).collect();
        let order = tab_order(&pinned, &group);
        if order.iter().enumerate().any(|(k, &i)| k != i) {
            let active = self.tabs.get(self.active).map(|t| t.id);
            let mut slots: Vec<Option<Tab>> = self.tabs.drain(..).map(Some).collect();
            self.tabs = order.iter().filter_map(|&i| slots[i].take()).collect();
            if let Some(i) = active.and_then(|id| self.idx_of(id)) {
                self.active = i;
            }
            self.session_dirty = true;
        }
        let used: HashSet<u32> = self.tabs.iter().filter_map(|t| t.group).collect();
        let before = self.groups.len();
        self.groups.retain(|g| used.contains(&g.id));
        if self.groups.len() != before {
            self.session_dirty = true;
        }
        self.ui_dirty = true;
    }

    /// Épingle (à la fin des épinglés) ou détache (juste après eux) un onglet.
    fn set_pinned(&mut self, i: usize, pinned: bool) {
        if self.tabs.get(i).map(|t| t.pinned == pinned).unwrap_or(true) {
            return;
        }
        let active = self.tabs.get(self.active).map(|t| t.id);
        let mut tab = self.tabs.remove(i);
        tab.pinned = pinned;
        tab.group = None;
        let n = self.tabs.iter().filter(|t| t.pinned).count();
        self.tabs.insert(n, tab);
        if let Some(a) = active.and_then(|a| self.idx_of(a)) {
            self.active = a;
        }
        self.normalize_tabs();
        self.session_dirty = true;
    }

    fn duplicate_tab(&mut self, i: usize) {
        let Some(t) = self.tabs.get(i) else { return };
        let (url, private, group) = (t.url.clone(), t.private, t.group);
        let url = if url.is_empty() { NEWTAB.to_string() } else { url };
        self.active = i;
        self.open_tab(&url, private, true, true);
        if let Some(t) = self.tabs.get_mut(self.active) {
            t.group = group;
        }
        self.normalize_tabs();
    }

    /// Ferme les onglets choisis (du dernier au premier) ; les onglets épinglés ne sont jamais fermés en lot.
    fn close_many(&mut self, ids: Vec<u32>) {
        for id in ids {
            if let Some(i) = self.idx_of(id) {
                if !self.tabs[i].pinned {
                    self.close_tab(i);
                }
            }
        }
    }

    fn new_group(&mut self, tab_ids: &[u32]) -> u32 {
        let id = self.next_group;
        self.next_group += 1;
        // couleur pas encore prise, dans l'ordre de la palette
        let color = GROUP_COLORS
            .iter()
            .map(|(c, _)| *c)
            .find(|c| !self.groups.iter().any(|g| g.color == *c))
            .unwrap_or(GROUP_COLORS[(id as usize) % GROUP_COLORS.len()].0);
        self.groups.push(TabGroup { id, name: String::new(), color: color.to_string(), collapsed: false });
        for t in self.tabs.iter_mut().filter(|t| tab_ids.contains(&t.id)) {
            t.pinned = false;
            t.group = Some(id);
        }
        self.normalize_tabs();
        self.session_dirty = true;
        id
    }

    fn set_group(&mut self, tab: u32, group: Option<u32>) {
        if let Some(i) = self.idx_of(tab) {
            // il rejoint le groupe à sa fin
            let t = &mut self.tabs[i];
            t.pinned = false;
            t.group = group;
            if let Some(g) = group {
                let last = self.tabs.iter().rposition(|x| x.group == Some(g) && x.id != tab);
                if let Some(last) = last {
                    let to = if last > i { last } else { last + 1 };
                    let active = self.tabs.get(self.active).map(|t| t.id);
                    let t = self.tabs.remove(i);
                    self.tabs.insert(to.min(self.tabs.len()), t);
                    if let Some(a) = active.and_then(|a| self.idx_of(a)) {
                        self.active = a;
                    }
                }
            }
        }
        self.normalize_tabs();
        self.session_dirty = true;
    }

    /// Replie ou déplie un groupe ; replié, il ne garde pas l'onglet affiché.
    fn toggle_group(&mut self, g: u32) {
        let Some(gr) = self.groups.iter_mut().find(|x| x.id == g) else { return };
        gr.collapsed = !gr.collapsed;
        let collapsed = gr.collapsed;
        self.session_dirty = true;
        self.ui_dirty = true;
        if collapsed && self.tabs.get(self.active).map(|t| t.group == Some(g)).unwrap_or(false) {
            let a = self.active;
            let next = (a + 1..self.tabs.len()).chain((0..a).rev()).find(|&k| self.tabs[k].group != Some(g));
            match next {
                Some(k) => {
                    // ne pas déplier tout de suite le groupe qu'on vient de replier
                    self.show_tab(k);
                }
                None => {
                    self.open_tab(NEWTAB, false, true, false);
                    if let Some(t) = self.tabs.last_mut() {
                        t.group = None;
                    }
                }
            }
            if let Some(gr) = self.groups.iter_mut().find(|x| x.id == g) {
                gr.collapsed = true;
            }
        }
    }

    /// Menu du clic droit sur un onglet.
    fn tab_menu(&mut self, id: u32, x: f64, y: f64, from_side: bool) {
        use sys::MenuItem as M;
        let Some(i) = self.idx_of(id) else { return };
        let t = &self.tabs[i];
        let (pinned, muted, private, url, group) = (t.pinned, t.muted, t.private, t.url.clone(), t.group);
        let web = url.starts_with("http");
        let starred = self.bookmarks.contains(&url);
        let right = self.tabs[i + 1..].iter().any(|t| !t.pinned);
        let others = self.tabs.iter().any(|t| t.id != id && !t.pinned);
        let mut grp: Vec<M> = vec![M::new(10, "Nouveau groupe")];
        let others_groups: Vec<&TabGroup> = self.groups.iter().filter(|g| Some(g.id) != group).collect();
        if !others_groups.is_empty() {
            grp.push(M::Sep);
            for g in others_groups {
                let name = if g.name.is_empty() { format!("Groupe {}", group_color_name(&g.color).to_lowercase()) } else { g.name.clone() };
                grp.push(M::new(1000 + g.id, &name));
            }
        }
        let mut items = vec![
            M::new(1, "Nouvel onglet à droite"),
            M::Sep,
            M::new(2, "Actualiser\tF5"),
            M::new(3, "Dupliquer"),
            M::new(4, if pinned { "Détacher" } else { "Épingler" }),
            M::new(5, if muted { "Réactiver le son du site" } else { "Couper le son du site" }),
            M::Sep,
            M::Sub { label: rustngo::i18n::tr("Ajouter au groupe"), items: grp },
        ];
        if group.is_some() {
            items.push(M::new(11, "Retirer du groupe"));
        }
        items.extend([
            M::Sep,
            M::Sub { label: rustngo::i18n::tr("Capturer"), items: vec![M::new(30, "Toute la page"), M::new(31, "La partie visible"), M::new(32, "Une zone à choisir…")] },
            M::when(40, if self.pip_tab() == Some(id) { "Remettre la vidéo dans l'onglet" } else { "Vidéo flottante\tAlt+P" }, web),
            M::when(6, "Copier l'adresse", web),
            M::when(7, if starred { "Retirer des favoris" } else { "Ajouter aux favoris" }, web),
            M::when(8, "Ouvrir dans un onglet privé", web && !private),
            M::Sep,
            M::new(20, "Fermer\tCtrl+W"),
            M::when(21, "Fermer les autres onglets", others),
            M::when(22, "Fermer les onglets à droite", right),
            M::when(23, "Rouvrir l'onglet fermé\tCtrl+Maj+T", !self.closed.is_empty()),
        ]);
        let choice = self.popup(&items, x, y, from_side);
        let Some(i) = self.idx_of(id) else { return };
        match choice {
            1 => {
                self.active = i;
                self.open_tab(NEWTAB, false, true, true);
                self.focus_address();
            }
            2 => {
                if let Some(wv) = &self.tabs[i].wv {
                    let _ = wv.reload();
                } else {
                    self.show_tab(i);
                }
            }
            3 => self.duplicate_tab(i),
            4 => self.set_pinned(i, !pinned),
            5 => {
                let t = &mut self.tabs[i];
                t.muted = !t.muted;
                if let Some(wv) = &t.wv {
                    wv2::set_muted(&wv.webview(), t.muted);
                }
            }
            6 => {
                sys::set_clipboard_text(&url);
            }
            7 => {
                let title = self.tabs[i].title.clone();
                self.bookmarks.toggle(&url, &title, now_ms());
                self.bookmarks.save(&self.paths.bookmarks());
                if self.panel_kind == "bookmarks" {
                    self.panel_dirty = true;
                }
            }
            8 => self.open_tab(&url, true, true, false),
            10 => {
                let g = self.new_group(&[id]);
                self.rename_group(g, from_side);
            }
            11 => self.set_group(id, None),
            20 => self.close_tab(i),
            21 => {
                let ids: Vec<u32> = self.tabs.iter().filter(|t| t.id != id).map(|t| t.id).rev().collect();
                self.close_many(ids);
            }
            22 => {
                let ids: Vec<u32> = self.tabs[i + 1..].iter().map(|t| t.id).rev().collect();
                self.close_many(ids);
            }
            23 => self.action("reopenTab"),
            40 => {
                if self.pip_tab() == Some(id) {
                    self.end_pip();
                } else {
                    if i != self.active {
                        self.show_tab(i);
                    }
                    self.action("pip");
                }
            }
            30..=32 => {
                if i != self.active {
                    self.show_tab(i);
                }
                self.capture(["full", "visible", "zone"][(choice - 30) as usize]);
            }
            c if c > 1000 => self.set_group(id, Some(c - 1000)),
            _ => {}
        }
        self.ui_dirty = true;
    }

    /// Menu du clic droit sur l'étiquette d'un groupe.
    fn group_menu(&mut self, g: u32, x: f64, y: f64, from_side: bool) {
        use sys::MenuItem as M;
        let Some(gr) = self.groups.iter().find(|x| x.id == g).cloned() else { return };
        let colors: Vec<M> = GROUP_COLORS.iter().enumerate().map(|(k, (c, name))| M::check(100 + k as u32, name, gr.color == *c)).collect();
        let items = vec![
            M::new(1, "Nouvel onglet dans ce groupe"),
            M::new(2, "Renommer le groupe…"),
            M::Sub { label: rustngo::i18n::tr("Couleur"), items: colors },
            M::new(3, if gr.collapsed { "Déplier le groupe" } else { "Replier le groupe" }),
            M::Sep,
            M::new(4, "Dégrouper"),
            M::new(5, "Fermer le groupe"),
        ];
        match self.popup(&items, x, y, from_side) {
            1 => {
                if let Some(last) = self.tabs.iter().rposition(|t| t.group == Some(g)) {
                    self.active = last;
                    self.open_tab(NEWTAB, false, true, true);
                    self.focus_address();
                }
            }
            2 => self.rename_group(g, from_side),
            3 => self.toggle_group(g),
            4 => {
                for t in self.tabs.iter_mut().filter(|t| t.group == Some(g)) {
                    t.group = None;
                }
                self.normalize_tabs();
            }
            5 => {
                let ids: Vec<u32> = self.tabs.iter().filter(|t| t.group == Some(g)).map(|t| t.id).rev().collect();
                self.close_many(ids);
            }
            c @ 100..=199 => {
                if let (Some(gr), Some((col, _))) = (self.groups.iter_mut().find(|x| x.id == g), GROUP_COLORS.get((c - 100) as usize)) {
                    gr.color = col.to_string();
                }
            }
            _ => {}
        }
        self.session_dirty = true;
        self.ui_dirty = true;
    }

    /// Champ de nom du groupe dans la barre d'onglets (là où le groupe est affiché).
    fn rename_group(&mut self, g: u32, from_side: bool) {
        self.flush_ui_now();
        let target = if from_side { self.sidebar.as_ref().unwrap_or(&self.toolbar) } else { &self.toolbar };
        let _ = target.focus();
        let _ = target.evaluate_script(&format!("RENAME({g})"));
    }

    /// Menu natif à la position (x, y) donnée en pixels CSS de la barre (ou de la barre latérale).
    fn popup(&mut self, items: &[sys::MenuItem], x: f64, y: f64, from_side: bool) -> u32 {
        #[cfg(windows)]
        use tao::platform::windows::WindowExtWindows;
        let scale = self.window.scale_factor();
        let (ox, oy) = if from_side { (0.0, self.top_height()) } else { (0.0, 0.0) };
        sys::popup_menu(self.window.hwnd(), ((x + ox) * scale) as i32, ((y + oy) * scale) as i32, items)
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
        // « yt chat » : recherche sur YouTube
        let url = match keyword_search(text, &self.settings.search_keywords) {
            Some((_, u)) => u,
            None => to_url(text, &self.settings.search_engine),
        };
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
        if rustngo::store::feature_of(a).map(|f| !self.settings.feature(f)).unwrap_or(false) {
            return;
        }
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
            "find" => self.open_find(),
            "darkSite" => {
                let host = self.tabs.get(self.active).map(|t| host_of(&t.url)).unwrap_or_default();
                if !host.is_empty() {
                    let on = !self.dark_for(&host);
                    self.set_dark_site(&host, on);
                }
            }
            "copySite" => {
                let host = self.tabs.get(self.active).map(|t| host_of(&t.url)).unwrap_or_default();
                if !host.is_empty() {
                    let on = !self.copy_for(&host);
                    self.set_copy_site(&host, on);
                    let msg = if on { format!("Sélection et copie du texte débloquées sur {host}.") } else { format!("Sélection et copie du texte : {host} décide à nouveau.") };
                    self.info("copy", &msg);
                }
            }
            "reader" => self.toggle_reader(),
            "library" => self.toggle_panel("library"),
            "follow" => self.toggle_follow(),
            "pinTab" => {
                let a = self.active;
                let p = self.tabs.get(a).map(|t| t.pinned).unwrap_or(false);
                self.set_pinned(a, !p);
            }
            "duplicateTab" => self.duplicate_tab(self.active),
            "verticalTabs" => {
                let v = !self.settings.vertical_tabs;
                self.set_setting("vertical_tabs", json!(v));
            }
            "zoomReset" => {
                if let Some(wv) = self.active_wv() {
                    let _ = wv.zoom(1.0);
                }
            }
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
            "history" | "downloads" | "settings" | "shield" | "system" | "claude" | "bookmarks" | "sync" => self.toggle_panel(a),
            "allSettings" => self.open_settings(""),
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
                if self.tabs.get(self.active).map(|t| t.reader).unwrap_or(false) {
                    let a = self.active;
                    self.reader_off(a);
                } else if self.find_open {
                    self.close_find();
                } else if self.fs_user && !self.fs_page {
                    self.fs_user = false;
                    self.apply_fullscreen();
                } else {
                    self.close_panel();
                }
            }
            "speak" => {
                let a = self.active;
                self.run_article(a, "speak");
            }
            "later" => {
                let a = self.active;
                self.run_article(a, "keep");
            }
            "articleNothing" => self.info("reader", "Pas d'article à mettre en page sur cette page."),
            "keepNothing" => self.info("later", "Pas d'article à garder sur cette page."),
            "screenshot" => self.screenshot_menu(),
            "pip" => {
                if self.pip.is_some() {
                    self.end_pip();
                } else if let Some(t) = self.tabs.get(self.active) {
                    if let (Some(wv), true) = (&t.wv, t.url.starts_with("http")) {
                        let p = self.proxy.clone();
                        let id = t.id;
                        let js = "(()=>{try{return window.__rngPage&&window.__rngPage.pip?(window.__rngPage.pip(true)?'ok':'none'):'noscript'}catch(e){return 'err:'+e}})()";
                        wv2::exec(&wv.webview(), js, move |res| {
                            let r = res.unwrap_or_default();
                            let _ = p.send_event(Ev::Action(if r == "\"ok\"" { format!("pipReady{id}") } else { format!("pipNone{r}") }));
                        });
                    }
                }
            }
            _ if a.starts_with("pipNone") => {
                let why = a.trim_start_matches("pipNone");
                if why != "\"none\"" {
                    debug_log(&self.paths, &format!("vidéo flottante : {why}"));
                }
                self.info("pip", "Aucune vidéo à sortir sur cette page.");
            }
            _ if a.starts_with("pipReady") => {
                self.pip_request = a.trim_start_matches("pipReady").parse::<u32>().ok();
            }
            "shotCopied" => self.info("shot", "Image copiée : colle-la où tu veux (Ctrl+V)."),
            "shotCopyFail" => self.info("shot", "L'image n'a pas pu être copiée (trop grande ?). Le fichier est dans Téléchargements."),
            "speakNothing" => self.info("reader", "Rien à lire à voix haute ici : sélectionne un passage, ou ouvre un article."),
            _ if a.starts_with("articleOn") => {
                if let Some(i) = a.trim_start_matches("articleOn").parse::<u32>().ok().and_then(|id| self.idx_of(id)) {
                    self.tabs[i].reader = true;
                    self.ui_dirty = true;
                }
            }
            _ if a.starts_with("readerFail") => {
                // la page n'a pas pu passer en mode lecture
                if let Some(i) = a.trim_start_matches("readerFail").parse::<u32>().ok().and_then(|id| self.idx_of(id)) {
                    self.reader_off(i);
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
        // commandes d'une fonction coupée : absentes
        items.retain(|s| s.kind != "cmd" || rustngo::store::feature_of(&s.act).map(|f| self.settings.feature(f)).unwrap_or(true));
        // pages retrouvées par un mot de leur texte : deux au plus, après les autres suggestions
        if !tabs_only && q.trim().chars().count() >= 3 && items.len() < 8 {
            if let Some(ix) = &self.page_index {
                let hits = ix.lock().map(|ix| ix.search(q, 4)).unwrap_or_default();
                let fresh: Vec<_> = hits.into_iter().filter(|h| !items.iter().any(|s| s.url == h.url)).take(2).collect();
                for h in fresh {
                    let title = if h.title.is_empty() { h.url.clone() } else { h.title };
                    items.push(rustngo::store::Sugg { kind: "hist", title, url: h.url, tab: None, act: String::new() });
                }
            }
        }
        // mot-clé de recherche : « yt chat » → « chat — Rechercher sur YouTube »
        if !tabs_only {
            if let Some((name, url)) = keyword_search(q, &self.settings.search_keywords) {
                let rest = q.trim_start().split_once(char::is_whitespace).map(|(_, r)| r.trim().to_string()).unwrap_or_default();
                let kw = rustngo::store::Sugg { kind: "kw", title: rest, url, tab: None, act: name };
                if items.first().map(|s| s.kind == "search").unwrap_or(false) {
                    items[0] = kw;
                } else {
                    items.insert(0, kw);
                }
            }
        }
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
            self.suggest = new_builder()
                .with_environment(self.env.clone())
                .with_ui_protocol()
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
                .build_child(&self.window)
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
        #[cfg(windows)]
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW};
            let _ = SetWindowPos(wv.hwnd(), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = wv.controller().SetIsVisible(true);
        }
        #[cfg(target_os = "linux")]
        {
            raise_view(wv, x.max(0.0), y + 1.0);
            let _ = wv.set_visible(true);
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
            "kw" => self.navigate(&s.url, new_tab),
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
            .map(|r| json!({"u": r.url, "t": r.title, "f": r.frac, "ago": now.saturating_sub(r.ts) / 60_000, "n": self.library.get(&r.series).map(|f| f.unread()).unwrap_or(0), "next": self.library.get(&r.series).filter(|f| f.unread() > 0).map(|f| f.next_url())}))
            .collect();
        let engine = match self.settings.search_engine.as_str() {
            "duckduckgo" => ("https://duckduckgo.com/", "DuckDuckGo"),
            "qwant" => ("https://www.qwant.com/", "Qwant"),
            "bing" => ("https://www.bing.com/search", "Bing"),
            "ecosia" => ("https://www.ecosia.org/search", "Ecosia"),
            "brave" => ("https://search.brave.com/search", "Brave Search"),
            _ => ("https://www.google.com/search", "Google"),
        };
        let html = NEWTAB_HTML
            .replace("__ACTION__", engine.0)
            .replace("__ENGINE__", engine.1)
            .replace("__DATA__", &json!({"top": top, "favs": favs, "read": read, "bg": self.newtab_background(), "accent": self.settings.accent}).to_string().replace("</", "<\\/"));
        rustngo::i18n::page(&html)
    }

    fn push_ui(&mut self) {
        // la barre de favoris apparaît ou disparaît (nouvel onglet ↔ page) : hauteur de la barre d'outils
        let bm = self.bm_visible();
        if bm != self.bm_shown {
            self.bm_shown = bm;
            self.layout();
        }
        let bm_state = self.bm_json();
        let ext_state = {
            let url = self.tabs.get(self.active).map(|t| t.url.as_str()).unwrap_or("");
            // page d'une extension dans une boutique : bouton « Ajouter à RustNgo », ou « Installée » si elle l'est déjà
            let on_store = rustngo::extensions::store_id(url).filter(|_| cfg!(windows) && !rustngo::extensions::is_id(url.trim()));
            let installed = on_store.as_ref().map(|(_, id)| self.exts.iter().any(|e| e.store_id == *id || e.id == *id)).unwrap_or(false);
            let store = on_store.is_some() && !installed;
            let pins: Vec<Value> = self.exts.iter().filter(|e| e.pinned && e.enabled).map(|e| json!({"id": e.id, "name": e.name, "icon": Self::ext_icon(e)})).collect();
            json!({"on": cfg!(windows) && self.settings.feature("extensions"), "pins": pins, "store": store && self.settings.feature("extensions"), "installed": installed, "busy": self.ext_busy,
                   "open": self.ext_popup.as_ref().map(|(id, _)| id.clone()).unwrap_or_default()})
        };
        let Some(a) = self.tabs.get(self.active) else { return };
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .map(|t| {
                json!({
                    "id": t.id, "title": t.title, "url": t.url, "private": t.private, "loading": t.loading && t.wv.is_some(),
                    "audio": t.audio, "muted": t.muted, "favicon": if t.private { "" } else { &t.favicon },
                    "sleeping": t.wv.is_none() || t.suspended, "pinned": t.pinned, "group": t.group,
                    "floating": self.pip.as_ref().map(|p| p.tab == t.id).unwrap_or(false),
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
                    .or_else(|| self.dl_notice.as_ref().map(|(text, _)| json!({"text": text, "site": true, "kind": "dl"})))
                    .or_else(|| {
                        self.notice.as_ref().map(|n| {
                            json!({"text": n.text, "site": !n.always.is_empty(), "kind": n.kind,
                                   "labels": {"allow": n.allow, "always": n.always, "deny": n.deny, "good": n.good}})
                        })
                    }),
            },
            "sec": self.tabs.get(self.active).filter(|t| t.sec_url == t.url).map(|t| t.security.iter().map(|f| f.level).max().unwrap_or(0)).unwrap_or(0),
            "secChecked": self.tabs.get(self.active).map(|t| t.sec_url == t.url && t.url.starts_with("http")).unwrap_or(false),
            "claudeOn": self.settings.claude_enabled && self.settings.feature("claude"), "claudePending": self.claude.pending.len(),
            "groups": self.groups, "vertical": self.settings.vertical_tabs,
            "chapter": a.chapter.as_ref().filter(|_| !a.private && self.settings.feature("library")).map(|c| json!({"followed": self.library.is_followed(&c.series), "name": c.name, "num": c.num})),
            "unread": if self.settings.feature("library") { self.library.unread_total() } else { 0 }, "reader": a.reader, "article": a.article && a.url.starts_with("http"),
            "eco": self.eco_active(), "maximized": self.window.is_maximized(), "nativeFrame": cfg!(target_os = "linux"),
            "syncOn": self.settings.sync_enabled && self.settings.feature("sync"), "syncAsk": self.phone_asking(),
            "zoom": if (a.zoom - 1.0).abs() < 0.005 { 0 } else { (a.zoom * 100.0).round() as i64 },
            "find": if self.find_open { json!({"q": self.find_q, "i": self.find_res.0, "n": self.find_res.1}) } else { Value::Null },
            "bm": bm_state,
            "ext": ext_state,
            "tb": self.settings.toolbar_buttons,
            "off": self.settings.features_off,
        });
        let js = format!("U({state})");
        let _ = self.toolbar.evaluate_script(&js);
        if let Some(sb) = &self.sidebar {
            let _ = sb.evaluate_script(&js);
        }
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
                self.push_keys();
                self.push_accent();
            }
            "jsError" => debug_log(&self.paths, &format!("barre : {}", m["m"])),
            "i18nMissing" => debug_log(&self.paths, &format!("à traduire (barre) : {}", m["list"])),
            "activate" => {
                if let Some(i) = self.idx_of(id) {
                    self.show_tab(i);
                    // bouton de la souris encore appuyé : la barre garde la main (l'onglet peut être glissé),
                    // la page la reprend au relâchement
                    if m["hold"].as_bool().unwrap_or(false) {
                        let bar = if m["side"].as_bool().unwrap_or(false) { self.sidebar.as_ref().unwrap_or(&self.toolbar) } else { &self.toolbar };
                        let _ = bar.focus();
                    }
                }
            }
            "close" => {
                if let Some(i) = self.idx_of(id) {
                    self.close_tab(i);
                }
            }
            // onglet glissé à la souris : posé avant ou après un autre onglet
            "moveTab" => {
                let target = m["target"].as_u64().unwrap_or(0) as u32;
                if let (Some(i), Some(j)) = (self.idx_of(id), self.idx_of(target)) {
                    let after = m["after"].as_bool().unwrap_or(false);
                    let to = if after { if j >= i { j } else { j + 1 } } else if j > i { j - 1 } else { j };
                    self.move_tab(i, to);
                }
                self.ui_dirty = true;
            }
            // boutons et zones de la fenêtre (plus de barre de titre Windows)
            "winDrag" => {
                let _ = self.window.drag_window();
            }
            "winMin" => self.window.set_minimized(true),
            "winMax" => {
                let m = self.window.is_maximized();
                self.window.set_maximized(!m);
                self.ui_dirty = true;
            }
            "winClose" => {
                if self.close_requested() {
                    self.quit_requested = true;
                }
            }
            "winResize" => {
                use tao::window::ResizeDirection as R;
                let dir = match m["dir"].as_str().unwrap_or("") {
                    "n" => Some(R::North),
                    "ne" => Some(R::NorthEast),
                    "nw" => Some(R::NorthWest),
                    _ => None,
                };
                if let Some(d) = dir {
                    if !self.window.is_maximized() {
                        let _ = self.window.drag_resize_window(d);
                    }
                }
            }
            // menu ⋮ : tout ce qui n'est pas dans la barre
            "mainMenu" => self.main_menu(m["x"].as_f64().unwrap_or(0.0), m["y"].as_f64().unwrap_or(0.0)),
            // clic droit sur un bouton facultatif de la barre
            "tbMenu" => {
                let b = m["b"].as_str().unwrap_or("").to_string();
                if rustngo::store::TOOLBAR_BUTTONS.contains(&b.as_str()) {
                    use sys::MenuItem as M;
                    let items = [M::new(1, "Retirer de la barre d'outils"), M::Sep, M::new(2, "Personnaliser la barre d'outils…")];
                    match self.popup(&items, m["x"].as_f64().unwrap_or(0.0), m["y"].as_f64().unwrap_or(0.0), false) {
                        1 => self.toggle_tb_button(&b),
                        2 => self.open_settings("apparence"),
                        _ => {}
                    }
                }
            }
            // extensions
            "extMenu" => self.ext_menu(m["x"].as_f64().unwrap_or(0.0), m["y"].as_f64().unwrap_or(0.0)),
            "extPopup" => {
                let id = m["ext"].as_str().unwrap_or("").to_string();
                self.ext_popup_toggle(&id);
            }
            "extInstall" => {
                let u = m["u"].as_str().unwrap_or("").to_string();
                self.ext_install(&u);
                if self.panel_kind != "extensions" || self.panel.is_none() {
                    self.toggle_panel("extensions");
                }
            }
            // barre de favoris
            "bmOpen" => {
                let u = m["u"].as_str().unwrap_or("").to_string();
                let how = m["how"].as_u64().unwrap_or(0) as u8;
                self.bm_open(&u, how);
            }
            "bmFolder" => {
                let p = m["p"].as_str().unwrap_or("").to_string();
                self.bm_folder_menu(&[p], m["x"].as_f64().unwrap_or(0.0), m["y"].as_f64().unwrap_or(0.0));
            }
            "bmOther" => {
                let roots = self.bookmarks.other_roots();
                self.bm_folder_menu(&roots, m["x"].as_f64().unwrap_or(0.0), m["y"].as_f64().unwrap_or(0.0));
            }
            "bmMore" => {
                // favoris de la barre qui ne tiennent pas dans la largeur
                let from = m["from"].as_u64().unwrap_or(0) as usize;
                let rest: Vec<rustngo::store::BarEntry> = self.bookmarks.bar().into_iter().skip(from).collect();
                let mut urls = Vec::new();
                let mut items = Vec::new();
                for e in rest.iter().take(300) {
                    match e {
                        rustngo::store::BarEntry::Link { url, title, .. } => {
                            urls.push(url.clone());
                            let label = if title.trim().is_empty() { url.clone() } else { title.clone() };
                            items.push(sys::MenuItem::new(urls.len() as u32, &label.chars().take(70).collect::<String>()));
                        }
                        rustngo::store::BarEntry::Folder { name, path } => {
                            urls.push(format!("\u{1}{path}"));
                            items.push(sys::MenuItem::new(urls.len() as u32, &format!("📁 {name}")));
                        }
                    }
                }
                let (x, y) = (m["x"].as_f64().unwrap_or(0.0), m["y"].as_f64().unwrap_or(0.0));
                let pick = self.popup(&items, x, y, false) as usize;
                if pick >= 1 && pick <= urls.len() {
                    let u = urls[pick - 1].clone();
                    match u.strip_prefix('\u{1}') {
                        Some(path) => self.bm_folder_menu(&[path.to_string()], x, y),
                        None => self.bm_open(&u, 0),
                    }
                }
            }
            "bmMenu" => {
                let u = m["u"].as_str().unwrap_or("").to_string();
                self.bm_menu(&u, m["x"].as_f64().unwrap_or(0.0), m["y"].as_f64().unwrap_or(0.0));
            }
            "bmMove" => {
                let u = m["u"].as_str().unwrap_or("");
                let before = m["before"].as_str().unwrap_or("");
                if u != before {
                    self.bookmarks.move_before(u, before);
                    self.bookmarks.save(&self.paths.bookmarks());
                    self.ui_dirty = true;
                    self.panel_dirty = true;
                }
            }
            "bmAdd" => {
                // lien ou onglet déposé sur la barre
                let u = m["u"].as_str().unwrap_or("").trim().to_string();
                let title: String = m["title"].as_str().unwrap_or("").chars().take(200).collect();
                if u.starts_with("http") && !self.bookmarks.contains(&u) {
                    self.bookmarks.toggle(&u, if title.is_empty() { &u } else { &title }, now_ms());
                    let before = m["before"].as_str().unwrap_or("");
                    self.bookmarks.move_before(&u, before);
                    self.bookmarks.save(&self.paths.bookmarks());
                    self.ui_dirty = true;
                    self.panel_dirty = true;
                }
            }
            "tabMenu" => {
                let side = m["side"].as_bool().unwrap_or(false);
                self.tab_menu(id, m["x"].as_f64().unwrap_or(0.0), m["y"].as_f64().unwrap_or(0.0), side);
            }
            "groupMenu" => {
                let g = m["g"].as_u64().unwrap_or(0) as u32;
                let side = m["side"].as_bool().unwrap_or(false);
                self.group_menu(g, m["x"].as_f64().unwrap_or(0.0), m["y"].as_f64().unwrap_or(0.0), side);
            }
            "groupToggle" => {
                let g = m["g"].as_u64().unwrap_or(0) as u32;
                self.toggle_group(g);
            }
            "groupName" => {
                let g = m["g"].as_u64().unwrap_or(0) as u32;
                let name: String = m["name"].as_str().unwrap_or("").trim().chars().take(40).collect();
                if let Some(gr) = self.groups.iter_mut().find(|x| x.id == g) {
                    gr.name = name;
                    self.session_dirty = true;
                }
                self.ui_dirty = true;
                if let Some(wv) = self.active_wv() {
                    let _ = wv.focus();
                }
            }
            "find" => {
                let q: String = m["q"].as_str().unwrap_or("").chars().take(300).collect();
                let dir = m["dir"].as_i64().unwrap_or(0);
                let case = m["case"].as_bool().unwrap_or(false);
                self.find(&q, dir, case);
            }
            "findClose" => self.close_find(),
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
            "suggReady" => {
                self.push_accent();
                self.render_suggest();
            }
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
                } else if self.notice_shown() {
                    self.on_notice_answer(&answer);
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

    /// Raccourcis clavier à jour dans les barres (touches → action).
    fn push_keys(&self) {
        let table = self.shared.keys.borrow().clone();
        let js = format!("KEYS({})", json!(table));
        let _ = self.toolbar.evaluate_script(&js);
        if let Some(sb) = &self.sidebar {
            let _ = sb.evaluate_script(&js);
        }
    }

    // -------------------------------------------------------------- Zoom retenu par site

    /// Zoom changé dans un onglet : s'il vient de l'utilisateur, il est retenu pour ce site.
    fn on_zoom(&mut self, id: u32, z: f64) {
        let Some(i) = self.idx_of(id) else { return };
        let t = &mut self.tabs[i];
        if (z - t.zoom).abs() < 0.005 {
            return; // c'est RustNgo qui l'a réglé
        }
        t.zoom = z;
        let host = host_of(&t.url);
        if !t.private && !host.is_empty() {
            if (z - 1.0).abs() < 0.005 {
                self.settings.zoom_sites.remove(&host);
            } else {
                self.settings.zoom_sites.insert(host, (z * 100.0).round() / 100.0);
            }
            let _ = save_json(&self.paths.settings(), &self.settings);
        }
        self.ui_dirty = true;
    }

    /// Règle le zoom de l'onglet sur celui retenu pour le site affiché (100 % sinon).
    fn apply_zoom(&mut self, i: usize) {
        let Some(t) = self.tabs.get_mut(i) else { return };
        let host = host_of(&t.url);
        let want = if host.is_empty() { 1.0 } else { self.settings.zoom_sites.get(&host).copied().unwrap_or(1.0) };
        if (want - t.zoom).abs() < 0.005 {
            return;
        }
        t.zoom = want;
        if let Some(wv) = &t.wv {
            let _ = wv.zoom(want);
        }
        if i == self.active {
            self.ui_dirty = true;
        }
    }

    // -------------------------------------------------------------- Rechercher dans la page

    fn open_find(&mut self) {
        if !self.find_open {
            self.find_open = true;
            self.find_res = (0, 0);
            self.layout();
        }
        self.flush_ui_now();
        let _ = self.toolbar.focus();
        let _ = self.toolbar.evaluate_script("FINDFOCUS()");
    }

    fn close_find(&mut self) {
        if !self.find_open {
            return;
        }
        self.find_open = false;
        if let Some(wv) = self.active_wv() {
            wv2::find_stop(&wv.webview());
            let _ = wv.focus();
        }
        self.layout();
        self.ui_dirty = true;
    }

    /// Recherche dans la page affichée : `dir` 0 = nouvelle recherche, 1 = suivant, -1 = précédent.
    fn find(&mut self, q: &str, dir: i64, case: bool) {
        let Some(t) = self.tabs.get(self.active) else { return };
        let Some(wv) = &t.wv else { return };
        let core = wv.webview();
        if q.is_empty() {
            wv2::find_stop(&core);
            self.find_q.clear();
            self.find_res = (0, 0);
            self.ui_dirty = true;
            return;
        }
        if dir != 0 && q == self.find_q {
            wv2::find_next(&core, dir > 0);
            return;
        }
        let fresh = q != self.find_q;
        self.find_q = q.to_string();
        if wv2::find_start(&core, &wv.environment(), q, case) {
            return;
        }
        // moteur WebView2 ancien : recherche de la page elle-même (sans numéro du résultat affiché)
        let id = t.id;
        let p = self.proxy.clone();
        let js = format!(
            "(()=>{{const q={q},cs={case};if({fresh})getSelection().removeAllRanges();window.find(q,cs,{back},true,false,false,false);\
             let t=(document.body&&document.body.innerText)||'',w=q;if(!cs){{t=t.toLowerCase();w=w.toLowerCase()}}\
             let n=0,i=0;while((i=t.indexOf(w,i))>=0){{n++;i+=w.length||1}}return n}})()",
            q = json!(q),
            back = dir < 0,
        );
        wv2::exec(&core, &js, move |res| {
            let n = res.and_then(|r| r.parse::<i32>().ok()).unwrap_or(0);
            let _ = p.send_event(Ev::FindRes(id, 0, n));
        });
    }

    // -------------------------------------------------------------- Panneau latéral

    fn toggle_panel(&mut self, kind: &str) {
        if rustngo::store::feature_of(kind).map(|f| !self.settings.feature(f)).unwrap_or(false) {
            return;
        }
        self.ext_popup = None;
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
            self.panel = new_builder()
                .with_environment(self.env.clone())
                .with_ui_protocol()
                .with_url("rustngo://localhost/panel.html")
                .with_bounds(rect(w - pw, top, pw, h - top))
                .with_ipc_handler(move |req| {
                    if ui_origin_ok(req.uri()) {
                        let _ = p.send_event(Ev::Panel(req.into_body()));
                    }
                })
                .with_browser_accelerator_keys(false)
                .build_child(&self.window)
                .map_err(|e| debug_log(&self.paths, &format!("panneau : création impossible : {e}")))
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
        self.panel_data_for(&self.panel_kind)
    }

    fn panel_data_for(&self, kind: &str) -> Value {
        let active = self.tabs.get(self.active);
        match kind {
            "downloads" => {
                let items: Vec<&Download> = self.downloads.items.iter().rev().collect();
                json!({"items": items, "recycle": self.settings.use_recycle_bin})
            }
            "history" => {
                let items = self.history.search(&self.hist_query, 400);
                let found: Vec<rustngo::fulltext::Hit> = match (&self.page_index, self.hist_query.trim().chars().count() >= 2) {
                    (Some(ix), true) => ix.lock().map(|ix| ix.search(&self.hist_query, 40)).unwrap_or_default(),
                    _ => Vec::new(),
                };
                json!({"items": items, "found": found, "textIndex": self.page_index.is_some(), "sessionOnly": self.settings.history_days == 0, "message": self.hist_message})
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
                    "dark": !host.is_empty() && self.dark_for(&host),
                    "copy": !host.is_empty() && self.copy_for(&host),
                    "tracking": s.tracking_prevention, "clearCookies": s.clear_cookies_on_exit,
                    "lists": self.lists_status,
                    "stats": self.shared.stats.borrow().summary(&today()),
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
                "shortcutDefs": SHORTCUTS.iter().map(|s| json!({"action": s.action, "label": s.label, "keys": s.keys})).collect::<Vec<_>>(),
                "keywordDefaults": default_keywords(),
                "updBusy": self.upd_busy, "eco": self.eco_active(), "battery": self.on_battery,
                "versionsBusy": self.versions_busy, "pin": self.settings.update_pin, "installing": self.installing,
                "versions": match &self.versions {
                    None => Value::Null,
                    Some(Ok(l)) => json!(l),
                    Some(Err(e)) => json!({"error": e}),
                },
            }),
            "extensions" => self.ext_panel(),
            "bookmarks" => {
                let local = sys::env_dir("LOCALAPPDATA", ".");
                let browsers: Vec<&str> = rustngo::import::BROWSERS
                    .iter()
                    .filter(|(_, rel)| !rustngo::import::profiles(&local.join(rel)).is_empty())
                    .map(|(n, _)| *n)
                    .collect();
                let edit = self.bm_edit.as_ref().and_then(|u| self.bookmarks.items.iter().find(|b| &b.url == u));
                json!({"items": self.bookmarks.items, "browsers": browsers, "message": self.import_msg, "busy": self.import_busy, "later": self.later.items,
                       "edit": edit, "folders": self.bookmarks.folders(), "bar": self.settings.bookmarks_bar, "barName": rustngo::store::BAR})
            }
            "library" => {
                let now = now_ms();
                let items: Vec<Value> = self
                    .library
                    .items
                    .iter()
                    .map(|f| {
                        json!({
                            "series": f.series, "name": f.name, "url": f.series_url, "cover": f.cover, "host": host_of(&f.series_url),
                            "readNum": f.read_num, "readUrl": f.read_url, "readAgo": if f.read_ts > 0 { now.saturating_sub(f.read_ts) / 60_000 } else { 0 },
                            "latestNum": f.latest_num, "unread": f.unread(), "next": f.next_url(),
                            "checkedAgo": if f.checked > 0 { Some(now.saturating_sub(f.checked) / 60_000) } else { None }, "problem": f.problem,
                        })
                    })
                    .collect();
                // lus récemment sans être suivis : pour reprendre ou suivre en un clic depuis le chapitre
                let recent: Vec<Value> = self
                    .reading
                    .items
                    .iter()
                    .filter(|r| !self.library.is_followed(&r.series))
                    .take(8)
                    .map(|r| json!({"title": r.title, "url": r.url, "frac": r.frac, "ago": now.saturating_sub(r.ts) / 60_000}))
                    .collect();
                json!({"items": items, "recent": recent, "status": self.lib_status, "checking": self.lib_check.is_some() || !self.lib_queue.is_empty()})
            }
            "system" => self.system_data(),
            "claude" => self.claude_data(),
            "sync" => self.phone_panel(),
            _ => json!({}),
        }
    }

    /// Page « Paramètres » ouverte dans un onglet : mêmes données que le panneau des réglages.
    /// `goto` : section à montrer (ouverte depuis les réglages rapides ou le menu).
    fn push_prefs(&mut self, only: Option<u32>) {
        let goto = std::mem::take(&mut self.prefs_goto);
        let ids: Vec<u32> = self.tabs.iter().filter(|t| t.url == REGLAGES && only.map(|o| o == t.id).unwrap_or(true)).map(|t| t.id).collect();
        if ids.is_empty() {
            return;
        }
        let mut data = self.panel_data_for("settings");
        if !goto.is_empty() {
            data["goto"] = json!(goto);
        }
        let js = format!("window.P&&P('settings',{data})");
        for id in ids {
            if let Some(wv) = self.idx_of(id).and_then(|i| self.tabs[i].wv.as_ref()) {
                let _ = wv.evaluate_script(&js);
            }
        }
    }

    fn prefs_ready(&mut self, id: u32) {
        self.push_prefs(Some(id));
        let a = &self.settings.accent;
        let ok = a.len() == 7 && a.starts_with('#') && a[1..].chars().all(|c| c.is_ascii_hexdigit());
        if let Some(wv) = self.idx_of(id).and_then(|i| self.tabs[i].wv.as_ref()) {
            let _ = wv.evaluate_script(&format!("window.ACC&&ACC({})", json!(if ok { a.as_str() } else { "" })));
        }
    }

    /// Ouvre (ou ramène) l'onglet « Paramètres », à une section si besoin ; les réglages rapides se ferment.
    fn open_settings(&mut self, section: &str) {
        if self.panel_kind == "settings" {
            self.close_panel();
        }
        self.prefs_goto = section.to_string();
        if let Some(i) = self.tabs.iter().position(|t| t.url == REGLAGES) {
            self.show_tab(i);
            self.push_prefs(None);
        } else {
            self.open_tab(REGLAGES, false, true, true);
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
            "ready" => {
                self.push_panel();
                self.push_accent();
            }
            "jsError" => debug_log(&self.paths, &format!("panneau : {}", m["m"])),
            "i18nMissing" => debug_log(&self.paths, &format!("à traduire (panneau) : {}", m["list"])),
            "close" => self.close_panel(),
            "openSettings" => {
                let section = m["section"].as_str().unwrap_or("").to_string();
                self.open_settings(&section);
            }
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
                if let Some(op) = self.shared.dl_ops.borrow_mut().remove(&id) {
                    wv2::cancel_download(&op);
                }
                // un téléchargement bloqué ne prévient jamais de son arrêt : il est marqué annulé tout de suite
                if let Some(d) = self.downloads.get_mut(id) {
                    if d.state == DlState::Progress {
                        d.state = DlState::Cancelled;
                        d.finished = now_ms();
                        d.speed = 0;
                    }
                }
                self.downloads.dirty = true;
                self.panel_dirty = true;
                self.ui_dirty = true;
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
            // Sauvegarde, mises à jour, thème
            "backupExport" => self.backup_export(m["history"].as_bool().unwrap_or(false)),
            "backupImport" => self.backup_import(),
            "checkUpdate" => self.check_updates(true),
            "listVersions" => self.list_versions(),
            "installVersion" => {
                let tag = m["tag"].as_str().unwrap_or("").to_string();
                self.install_version(&tag);
            }
            "unpin" => {
                // retour aux mises à jour automatiques : la dernière version est cherchée tout de suite
                self.settings.update_pin.clear();
                self.settings.auto_update = true;
                let _ = save_json(&self.paths.settings(), &self.settings);
                self.check_updates(true);
                self.panel_dirty = true;
            }
            "newtabImage" => self.pick_newtab_image(),
            // Bibliothèque de scans
            "libOpen" => {
                let url = m["url"].as_str().unwrap_or("").to_string();
                if url.starts_with("http") {
                    self.navigate(&url, m["newTab"].as_bool().unwrap_or(true));
                }
            }
            "libUnfollow" => {
                let series = m["series"].as_str().unwrap_or("").to_string();
                self.library.unfollow(&series);
                let _ = save_json(&self.paths.library(), &self.library);
                self.panel_dirty = true;
                self.ui_dirty = true;
            }
            "libCheck" => {
                // tout vérifier maintenant (une série à la fois)
                for f in &self.library.items {
                    if !self.lib_queue.contains(&f.series) {
                        self.lib_queue.push_back(f.series.clone());
                    }
                }
                if self.lib_check.is_none() && !self.timers.iter().any(|(_, t)| *t == Timer::LibNext) {
                    self.timers.push((Instant::now(), Timer::LibNext));
                }
                self.panel_dirty = true;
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
                if !self.history.entries.iter().any(|e| e.url == url) {
                    let u = url.to_string();
                    self.with_index(move |ix| ix.remove(&u));
                }
                self.panel_dirty = true;
            }
            "clearData" => self.clear_data(&m),
            // Réglages et bouclier
            "set" => {
                let key = m["key"].as_str().unwrap_or("").to_string();
                self.set_setting(&key, m["value"].clone());
            }
            "showPanel" => {
                let name = m["name"].as_str().unwrap_or("").to_string();
                // liens des réglages rapides et de la page Paramètres vers les autres panneaux
                let known = ["sync", "settings", "history", "downloads", "bookmarks", "library", "extensions", "system", "claude"];
                if known.contains(&name.as_str()) && name != self.panel_kind {
                    self.toggle_panel(&name);
                }
            }
            "phonePair" | "phonePairStop" | "phoneAnswer" | "phoneRemove" => self.phone_panel_msg(t, &m),
            "laterOpen" => {
                let lid = m["v"].as_str().unwrap_or("").to_string();
                if self.later.items.iter().any(|x| x.id == lid) {
                    self.open_tab(&format!("{LATER}{lid}"), false, true, true);
                    if self.later.mark_read(&lid) {
                        self.save_later();
                        self.panel_dirty = true;
                    }
                }
            }
            "laterDel" => {
                let lid = m["v"].as_str().unwrap_or("").to_string();
                let dir = self.later_dir();
                self.later.remove(&dir, &lid);
                self.save_later();
                self.panel_dirty = true;
            }
            "statsReset" => {
                self.shared.stats.borrow_mut().reset();
                self.save_stats();
                self.panel_dirty = true;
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
            "siteDark" => {
                let host = self.tabs.get(self.active).map(|t| host_of(&t.url)).unwrap_or_default();
                if !host.is_empty() {
                    self.set_dark_site(&host, m["on"].as_bool().unwrap_or(false));
                }
            }
            "siteCopy" => {
                let host = self.tabs.get(self.active).map(|t| host_of(&t.url)).unwrap_or_default();
                if !host.is_empty() {
                    self.set_copy_site(&host, m["on"].as_bool().unwrap_or(false));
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
            "extInstall" => {
                let u = m["u"].as_str().unwrap_or("").to_string();
                self.ext_install(&u);
            }
            "extLoad" => self.ext_load_folder(),
            "extToggle" => {
                let ext = m["ext"].as_str().unwrap_or("").to_string();
                let on = m["on"].as_bool().unwrap_or(true);
                if let Some(e) = self.exts.iter_mut().find(|e| e.id == ext) {
                    e.enabled = on;
                    wv2::ext_act(&self.toolbar.webview(), &ext, wv2::ExtAct::Enable(on));
                    let _ = save_json(&self.paths.extensions(), &self.exts);
                }
                self.panel_dirty = true;
                self.ui_dirty = true;
            }
            "extPin" => {
                let ext = m["ext"].as_str().unwrap_or("");
                if let Some(e) = self.exts.iter_mut().find(|e| e.id == ext) {
                    e.pinned = m["on"].as_bool().unwrap_or(true);
                    let _ = save_json(&self.paths.extensions(), &self.exts);
                }
                self.panel_dirty = true;
                self.ui_dirty = true;
            }
            "extRemove" => {
                let ext = m["ext"].as_str().or(m["v"].as_str()).unwrap_or("").to_string();
                self.ext_remove(&ext);
            }
            "extOpen" | "extOpenOptions" => {
                let ext = m["ext"].as_str().or(m["v"].as_str()).unwrap_or("").to_string();
                if t == "extOpenOptions" || m["page"].as_str() == Some("options") {
                    if let Some(e) = self.exts.iter().find(|e| e.id == ext && !e.options.is_empty()) {
                        let url = format!("chrome-extension://{}/{}", e.id, e.options);
                        self.open_tab(&url, false, true, true);
                    }
                } else {
                    self.ext_popup_toggle(&ext);
                }
            }
            "bmEdit" => {
                self.bm_edit = m["url"].as_str().filter(|u| !u.is_empty()).map(|u| u.to_string());
                self.panel_dirty = true;
            }
            "bmSave" => {
                let url = m["url"].as_str().unwrap_or("").to_string();
                let title: String = m["title"].as_str().unwrap_or("").chars().take(300).collect();
                let new_url = m["newUrl"].as_str().unwrap_or("").trim().to_string();
                let folder: String = m["folder"].as_str().unwrap_or("").chars().take(200).collect();
                let ok = (new_url.starts_with("http") || new_url.starts_with("file:")) && self.bookmarks.edit(&url, &title, &new_url, &folder);
                if ok {
                    self.bm_edit = None;
                    self.bookmarks.save(&self.paths.bookmarks());
                    self.ui_dirty = true;
                    self.panel_dirty = true;
                }
                if let Some(p) = &self.panel {
                    let _ = p.evaluate_script(&format!("window.bmSaved&&bmSaved({ok})"));
                }
            }
            "bmBar" => {
                let v = m["mode"].as_str().unwrap_or("newtab");
                if ["always", "newtab", "never"].contains(&v) {
                    self.set_setting("bookmarks_bar", json!(v));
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
        let Ok(mut new) = serde_json::from_value::<Settings>(v) else { return };
        // fonctions coupées : seulement des noms connus, sans doublon
        new.features_off.retain(|f| rustngo::store::FEATURES.contains(&f.as_str()));
        new.features_off.sort();
        new.features_off.dedup();
        if key == "auto_update" && new.auto_update {
            // réactiver les mises à jour automatiques annule la version choisie à la main
            new.update_pin.clear();
        }
        let old = std::mem::replace(&mut self.settings, new);
        let s = &self.settings;
        self.tr_mode.store(local::mode_of(&s.translator), std::sync::atomic::Ordering::Relaxed);
        rustngo::scans::set_target(&s.scans_target);
        if old.scans_target != s.scans_target || old.translator != s.translator {
            // autre service de traduction : les bulles restées sans traduction (turc en « PC seul ») sont refaites
            self.retarget(old.scans_target == s.scans_target);
        }
        let s = &self.settings;
        self.shared.adblock.set(s.adblock_enabled);
        #[cfg(target_os = "linux")]
        wv2::set_rules_enabled(s.adblock_enabled);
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
        let index_changed = old.history_days != s.history_days || old.history_text != s.history_text;
        let rebuild_filters = old.hide_cookie_banners != s.hide_cookie_banners;
        let side_changed = old.vertical_tabs != s.vertical_tabs;
        if old.bookmarks_bar != s.bookmarks_bar {
            self.ui_dirty = true;
        }
        let look_changed = old.accent != s.accent || old.newtab_bg != s.newtab_bg;
        let eco_changed = old.eco_mode != s.eco_mode;
        let page_changed = old.mouse_gestures != s.mouse_gestures
            || old.dark_mode != s.dark_mode
            || old.dark_on != s.dark_on
            || old.dark_off != s.dark_off
            || old.sponsorblock != s.sponsorblock;
        if old.dark_mode != s.dark_mode {
            // les sites qui ont leur propre thème sombre le prennent
            wv2::set_color_scheme(&self.toolbar.webview(), if s.dark_mode == "on" { "dark" } else { "auto" });
        }
        if old.shortcuts != s.shortcuts {
            *self.shared.keys.borrow_mut() = shortcut_table(&s.shortcuts);
            self.push_keys();
        }
        let feats_changed = old.features_off != s.features_off;
        let claude_changed = old.claude_enabled != s.claude_enabled || (feats_changed && old.feature("claude") != s.feature("claude"));
        let phone_changed = old.sync_enabled != s.sync_enabled || (feats_changed && old.feature("sync") != s.feature("sync"));
        let scans_cut = feats_changed && old.feature("scans") && !s.feature("scans");
        let lang_changed = old.language != s.language;
        let _ = save_json(&self.paths.settings(), &self.settings);
        // réglages rapides, page « Paramètres » et barre (boutons affichés) suivent le changement
        self.panel_dirty = true;
        self.ui_dirty = true;
        if rebuild_filters {
            self.start_filters(false);
        }
        if side_changed {
            self.sync_sidebar();
        }
        if look_changed {
            self.push_accent();
            self.refresh_newtabs();
        }
        if eco_changed {
            self.ui_dirty = true;
        }
        if page_changed {
            self.sync_dark();
            self.push_page_cfg();
        }
        if index_changed {
            self.sync_page_index();
            if self.settings.history_days > 0 {
                let before = now_ms().saturating_sub(self.settings.history_days as u64 * 86_400_000);
                self.with_index(move |ix| ix.prune_before(before));
            }
        }
        if lang_changed {
            self.apply_language();
        }
        if phone_changed {
            self.phone_apply();
            self.panel_dirty = true;
            self.ui_dirty = true;
        }
        if claude_changed {
            self.claude_sync();
            if self.panel_kind == "claude" {
                self.panel_dirty = true;
            }
        }
        if feats_changed {
            self.apply_features(scans_cut);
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
            self.with_index(move |ix| if from == 0 { ix.clear() } else { ix.remove_range(from, now) });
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
                if finished_ok.is_some() && !self.window.is_focused() {
                    #[cfg(windows)]
                    use tao::platform::windows::WindowExtWindows;
                    sys::flash_taskbar(self.window.hwnd());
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
        self.taskbar_downloads();
        self.downloads.dirty = true;
        self.ui_dirty = true;
        if self.panel_kind == "downloads" {
            self.panel_dirty = true;
        }
    }

    /// Onglets (ouverts ou fermés) qui ont encore un téléchargement en cours.
    fn downloading_tabs(&self) -> std::collections::HashSet<u32> {
        let mut s: std::collections::HashSet<u32> = self
            .downloads
            .items
            .iter()
            .filter(|d| d.state == DlState::Progress)
            .filter_map(|d| self.dl_owner.get(&d.id).copied())
            .collect();
        // la vidéo flottante n'est jamais mise en veille non plus
        if let Some(t) = self.pip_tab() {
            s.insert(t);
        }
        s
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
        if msg.starts_with("{\"rng\":\"page\"") {
            if let Ok(m) = serde_json::from_str::<Value>(msg) {
                self.on_page(id, m);
            }
            return;
        }
        let Some(i) = self.idx_of(id) else { return };
        let internal_source = source.is_empty() || source.starts_with("about:") || source.starts_with("data:");
        if self.tabs[i].url == REGLAGES && internal_source {
            // page « Paramètres » : jeton de la session, puis le même traitement que le panneau
            if let Ok(m) = serde_json::from_str::<Value>(msg) {
                if m["n"].as_str() == Some(self.vols_nonce.as_str()) {
                    if m["t"].as_str() == Some("ready") {
                        self.prefs_ready(id);
                    } else {
                        self.on_panel(msg);
                    }
                }
            }
            return;
        }
        if self.tabs[i].url != VOLS || !internal_source {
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
                let trs = m["trs"].as_str().unwrap_or("").trim().to_string();
                if !rustngo::flights::valid_marker(&marker) {
                    return self.vols_post(id, &reply(false, json!({"error": "L'identifiant partenaire ne contient que des chiffres."})));
                }
                if !rustngo::flights::valid_project(&trs) {
                    return self.vols_post(id, &reply(false, json!({"error": "Le numéro du projet ne contient que des chiffres."})));
                }
                // clé laissée vide : on garde la clé enregistrée et on change seulement l'identifiant et le projet
                if token.is_empty() && !self.vols.token.is_empty() {
                    self.vols.marker = marker;
                    self.vols.trs = trs;
                    self.save_vols();
                    return self.vols_post(id, &reply(true, json!({"config": self.vols.public()})));
                }
                if !rustngo::flights::valid_token(&token) {
                    let e = "Cette clé n'a pas le bon format : une suite de lettres et de chiffres (32 en général), copiée depuis Travelpayouts.";
                    return self.vols_post(id, &reply(false, json!({"error": e})));
                }
                let p = self.proxy.clone();
                std::thread::spawn(move || {
                    let res = match sys::http_get(&rustngo::flights::token_check_url(), &[("X-Access-Token", &token)]) {
                        Ok((401 | 403, _)) => Err("refusée".to_string()),
                        Ok(_) => Ok(()),
                        Err(e) => Err(e),
                    };
                    let _ = p.send_event(Ev::VolsToken(id, rid, token, marker, trs, res));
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
            "target" => {
                // langue d'arrivée choisie dans le panneau des scans ("" : celle de l'interface)
                let code = m["code"].as_str().unwrap_or("");
                let code = if rustngo::scans::Target::CHOICES.iter().any(|t| t.code() == code) { code } else { "" };
                rustngo::scans::set_target(code);
                self.settings.scans_target = code.to_string();
                let _ = save_json(&self.paths.settings(), &self.settings);
                let t = rustngo::scans::target();
                // chapitres suivants : le script injecté porte la nouvelle langue
                self.scans_js = Rc::new(scans_script(&self.scans_nonce));
                self.scans_post(id, &reply(json!({"ok": true, "lang": t.code(), "offline": t.offline(), "localOnly": self.settings.translator == "local"})));
            }
            "font" => {
                // police chinoise, demandée par une page traduite vers le chinois
                let ok = m["name"].as_str() == Some("chinois");
                let d = if ok { rustngo::util::b64_encode(SCANS_FONT_ZH) } else { String::new() };
                self.scans_post(id, &reply(json!({"ok": ok, "d": d})));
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
                // Linux : commande d'installation de Tesseract et des langues manquantes
                #[cfg(target_os = "linux")]
                let hint = {
                    let have = ocr::available();
                    let missing: Vec<rustngo::scans::Lang> = rustngo::scans::Lang::ALL.iter().copied().filter(|l| !have.contains(l) && *l != rustngo::scans::Lang::En).collect();
                    ocr::install_hint(&missing)
                };
                #[cfg(windows)]
                let hint = "";
                self.scans_post(id, &reply(json!({"available": langs, "etude": etude, "subs": self.settings.subs_fr, "hint": hint,
                    "target": rustngo::scans::target_choice(), "offline": rustngo::scans::target().offline(), "localOnly": self.settings.translator == "local"})));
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
    fn image_hook(&self, core: &wv2::Wv, ts: &Rc<TabShared>) -> Option<i64> {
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
        if !self.settings.feature("vols") {
            return;
        }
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
        self.lib_tick();
        let bat = sys::on_battery();
        if bat != self.on_battery {
            self.on_battery = bat;
            self.ui_dirty = true;
        }
        // nouvelle version sur GitHub : 3 min après le lancement, puis toutes les 12 h
        let due = match self.upd_last {
            None => self.born.elapsed() > Duration::from_secs(180),
            Some(t) => t.elapsed() > Duration::from_secs(12 * 3600),
        };
        if self.settings.auto_update && self.settings.update_pin.is_empty() && due {
            self.check_updates(false);
        }
        // mode économie : les onglets en arrière-plan dorment plus tôt
        let eco = self.eco_active();
        let suspend_min = if eco { if self.settings.suspend_after_min == 0 { 1 } else { self.settings.suspend_after_min.min(1) } } else { self.settings.suspend_after_min };
        let discard_min = if eco { if self.settings.discard_after_min == 0 { 10 } else { self.settings.discard_after_min.min(10) } } else { self.settings.discard_after_min };
        let suspend = Duration::from_secs(suspend_min as u64 * 60);
        let discard = Duration::from_secs(discard_min as u64 * 60);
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
            if discard_min > 0 && idle >= discard && !t.private {
                // Libère toute la mémoire : l'onglet sera rechargé quand on y reviendra.
                t.wv = None;
                t.suspended = false;
                t.loading = false;
                changed = true;
            } else if suspend_min > 0 && idle >= suspend && !t.suspended {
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
            self.save_stats();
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
        if self.settings.history_days > 0 && self.last_index_prune.elapsed() > Duration::from_secs(6 * 3600) {
            self.last_index_prune = Instant::now();
            let before = now_ms().saturating_sub(self.settings.history_days as u64 * 86_400_000);
            self.with_index(move |ix| ix.prune_before(before));
        }
    }
}

/// Fait tourner la boucle de messages Windows jusqu'à une réponse (ou l'expiration du délai).
#[cfg(target_os = "linux")]
fn pump_until<T>(rx: &std::sync::mpsc::Receiver<T>, timeout: Duration) -> Option<T> {
    let start = Instant::now();
    loop {
        if let Ok(v) = rx.try_recv() {
            return Some(v);
        }
        if start.elapsed() > timeout {
            return None;
        }
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(windows)]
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

#[cfg(test)]
mod essais_taches {
    use super::task_arg;

    #[test]
    fn raccourcis_de_la_barre_des_taches() {
        assert_eq!(task_arg("--tache=vols").as_deref(), Some("rustngo:tache:vols"));
        assert_eq!(task_arg("--tache=prive").as_deref(), Some("rustngo:tache:prive"));
        assert_eq!(task_arg("--tache=effacer-tout"), None);
        assert_eq!(task_arg("https://exemple.fr"), None);
    }
}
