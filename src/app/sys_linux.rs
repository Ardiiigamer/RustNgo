//! Linux : mêmes fonctions de base que `sys.rs` (Windows) — fichiers, ouverture, HTTP, menus,
//! presse-papiers, mise à jour du programme.

#![allow(dead_code)]

use gtk::glib;
use gtk::prelude::*;
use soup::prelude::*;
use std::path::{Path, PathBuf};

pub fn h(s: &str) -> String {
    s.to_string()
}

// Fenêtre principale et zone des vues : nécessaires aux menus et boîtes de dialogue GTK.
thread_local! {
    static MAIN: std::cell::RefCell<Option<(gtk::ApplicationWindow, gtk::Fixed)>> = const { std::cell::RefCell::new(None) };
}

pub fn set_main(win: gtk::ApplicationWindow, area: gtk::Fixed) {
    MAIN.with(|m| *m.borrow_mut() = Some((win, area)));
}

fn main_window() -> Option<gtk::ApplicationWindow> {
    MAIN.with(|m| m.borrow().as_ref().map(|(w, _)| w.clone()))
}

const UA: &str = concat!("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 RustNgo/", env!("CARGO_PKG_VERSION"));

pub fn download_url(url: &str, dest: &Path) -> bool {
    let _ = std::fs::remove_file(dest);
    match http_get_bytes(url, &[], 512 * 1024 * 1024) {
        Ok((200, body)) => std::fs::write(dest, body).is_ok(),
        _ => false,
    }
}

/// Requête HTTP GET : code et corps de la réponse (sans cache ni cookies).
pub fn http_get(url: &str, headers: &[(&str, &str)]) -> Result<(u16, String), String> {
    let (status, body) = http_get_bytes(url, headers, 8 * 1024 * 1024)?;
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}

pub fn http_get_bytes(url: &str, headers: &[(&str, &str)], max: usize) -> Result<(u16, Vec<u8>), String> {
    match fetch(url, headers, max, true)? {
        Fetch::Done(status, body) => Ok((status, body)),
        Fetch::Redirect(_) => Err("redirection inattendue".into()),
    }
}

/// Adresse donnée par une page : seulement l'Internet public, chaque redirection revérifiée.
pub fn http_get_public(url: &str, headers: &[(&str, &str)], max: usize) -> Result<(u16, Vec<u8>), String> {
    let mut cur = url.to_string();
    for _ in 0..6 {
        if !rustngo::util::public_url(&cur) || !rustngo::util::resolves_public(&cur) {
            return Err("adresse refusée (PC ou réseau local)".into());
        }
        match fetch(&cur, headers, max, false)? {
            Fetch::Done(status, body) => return Ok((status, body)),
            Fetch::Redirect(loc) => cur = rustngo::util::join_url(&cur, &loc).ok_or("redirection invalide")?,
        }
    }
    Err("trop de redirections".into())
}

enum Fetch {
    Done(u16, Vec<u8>),
    Redirect(String),
}

thread_local! {
    // Une session libsoup par fil : les connexions déjà ouvertes resservent.
    static SESSION: soup::Session = {
        let s = soup::Session::new();
        s.set_user_agent(UA);
        s.set_timeout(20);
        s
    };
}

fn fetch(url: &str, headers: &[(&str, &str)], max: usize, follow: bool) -> Result<Fetch, String> {
    use glib::translate::IntoGlib;
    use soup::prelude::*;
    let msg = soup::Message::new("GET", url).map_err(|_| "adresse invalide".to_string())?;
    if let Some(h) = msg.request_headers() {
        for (k, v) in headers {
            if !k.is_empty() && !v.contains(['\r', '\n']) {
                h.append(k, v);
            }
        }
        if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("accept")) {
            h.append("Accept", "application/json");
        }
    }
    if !follow {
        msg.set_flags(soup::MessageFlags::NO_REDIRECT);
    }
    let body = SESSION.with(|s| s.send_and_read(&msg, None::<&gtk::gio::Cancellable>)).map_err(|_| "serveur injoignable (connexion Internet ?)".to_string())?;
    let status = msg.status().into_glib() as u16;
    if !follow && matches!(status, 301 | 302 | 303 | 307 | 308) {
        let loc = msg.response_headers().and_then(|h| h.one("Location")).map(|s| s.to_string());
        return loc.map(Fetch::Redirect).ok_or_else(|| "redirection sans adresse".into());
    }
    if body.len() > max {
        return Err("réponse trop grande".into());
    }
    Ok(Fetch::Done(status, body.to_vec()))
}

/// Linux : pas d'équivalent simple sans service système ; sans effet.
pub fn keep_awake(_on: bool) {}

/// Sous Linux, les dossiers de RustNgo sont réservés au compte de l'utilisateur (droits 700) :
/// la clé est gardée telle quelle, marquée pour la distinguer d'une clé Windows (DPAPI).
pub fn protect(secret: &str) -> Option<String> {
    if secret.is_empty() {
        return None;
    }
    Some(format!("lin:{}", rustngo::util::b64_encode(secret.as_bytes())))
}

pub fn unprotect(b64: &str) -> Option<String> {
    let data = rustngo::util::b64_decode(b64.strip_prefix("lin:")?)?;
    String::from_utf8(data).ok()
}

/// Dossier réservé au compte de l'utilisateur (comme les profils de Firefox ou Chromium).
pub fn make_private(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
}

pub fn run_elevated(_exe: &str, _args: &str) -> bool {
    false
}

/// Supprime un fichier ; avec `recycle`, il part dans la corbeille.
pub fn delete_file(path: &Path, recycle: bool) -> bool {
    if !path.exists() {
        return true;
    }
    if recycle {
        let f = gtk::gio::File::for_path(path);
        if f.trash(None::<&gtk::gio::Cancellable>).is_ok() {
            return true;
        }
    }
    std::fs::remove_file(path).is_ok()
}

pub fn open_path(path: &str) {
    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
}

/// Montre le fichier dans le gestionnaire de fichiers (ou ouvre son dossier).
pub fn show_in_folder(path: &str) {
    let p = Path::new(path);
    if p.exists() {
        if let Ok(uri) = glib::filename_to_uri(p, None) {
            let shown = std::process::Command::new("dbus-send")
                .args([
                    "--session",
                    "--dest=org.freedesktop.FileManager1",
                    "--type=method_call",
                    "/org/freedesktop/FileManager1",
                    "org.freedesktop.FileManager1.ShowItems",
                    &format!("array:string:{uri}"),
                    "string:",
                ])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if shown {
                return;
            }
        }
    }
    if let Some(dir) = p.parent() {
        open_path(&dir.to_string_lossy());
    }
}

pub fn error_box(title: &str, text: &str) {
    eprintln!("{title} : {text}");
    if gtk::is_initialized_main_thread() {
        let d = gtk::MessageDialog::new(main_window().as_ref(), gtk::DialogFlags::MODAL, gtk::MessageType::Error, gtk::ButtonsType::Ok, text);
        d.set_title(title);
        d.run();
        d.close();
    }
}

pub fn random_token() -> String {
    use std::io::Read;
    let mut buf = [0u8; 32];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).is_err() {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        buf[..16].copy_from_slice(&t.to_le_bytes());
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Dossiers de Windows traduits en dossiers Linux (XDG) : APPDATA → ~/.config,
/// LOCALAPPDATA → ~/.local/share, USERPROFILE → ~.
pub fn env_dir(var: &str, fallback: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = |v: &str, rel: &str| std::env::var_os(v).map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| home.clone().map(|h| h.join(rel)));
    let p = match var {
        "APPDATA" => xdg("XDG_CONFIG_HOME", ".config"),
        "LOCALAPPDATA" => xdg("XDG_DATA_HOME", ".local/share"),
        "USERPROFILE" => home.clone(),
        "TEMP" | "TMP" => Some(std::env::temp_dir()),
        other => std::env::var_os(other).map(PathBuf::from),
    };
    p.unwrap_or_else(|| fallback.into())
}

pub static VERSION_MARK: &str = concat!("RUSTNGO-VERSION=", env!("CARGO_PKG_VERSION"), ";");

/// Nom du programme téléchargé, en attente d'installation (à côté du programme).
pub const NEW_EXE: &str = "RustNgo.new";

fn parse_version(v: &str) -> (u32, u32, u32) {
    let mut it = v.split('.').map(|x| x.trim().parse::<u32>().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

fn file_version(path: &Path) -> Option<(u32, u32, u32)> {
    let data = std::fs::read(path).ok()?;
    let pat = b"RUSTNGO-VERSION=";
    let mut from = 0;
    while let Some(off) = data[from..].windows(pat.len()).position(|w| w == pat) {
        let start = from + off + pat.len();
        let rest = &data[start..(start + 20).min(data.len())];
        if let Some(end) = rest.iter().position(|&b| b == b';') {
            let v = &rest[..end];
            if !v.is_empty() && v.iter().all(|b| b.is_ascii_digit() || *b == b'.') && v.contains(&b'.') {
                return Some(parse_version(std::str::from_utf8(v).ok()?));
            }
        }
        from = start;
    }
    None
}

/// Une version plus récente attend-elle à côté du programme ?
pub fn ready_update() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let new = exe.parent()?.join(NEW_EXE);
    let current = parse_version(env!("CARGO_PKG_VERSION"));
    let v = file_version(&new).filter(|v| *v > current)?;
    Some(format!("{}.{}.{}", v.0, v.1, v.2))
}

/// Relance RustNgo (après une mise à jour installée).
pub fn spawn_updated() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    std::process::Command::new(exe).arg("--after-update").spawn().is_ok()
}

/// Au démarrage : installe la version téléchargée (RustNgo.new) à la place du programme, puis la
/// lance. Sous Linux, un programme en cours peut être remplacé ; l'ancien reste à côté (.old).
pub fn apply_pending_update() -> bool {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::hint::black_box(VERSION_MARK);
    let Ok(exe) = std::env::current_exe() else { return false };
    let Some(dir) = exe.parent() else { return false };
    let name = exe.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "RustNgo".into());
    let new = dir.join(NEW_EXE);
    let old = dir.join(format!("{name}.old"));
    let _ = std::fs::remove_file(&old);
    if !new.exists() {
        return false;
    }
    let current = parse_version(env!("CARGO_PKG_VERSION"));
    let rollback = dir.join("RustNgo.retour");
    let back = rollback.exists();
    let found = file_version(&new);
    match found {
        Some(v) if v > current || (back && v != current) => {}
        _ => {
            let _ = std::fs::remove_file(&rollback);
            let _ = std::fs::remove_file(&new);
            return false;
        }
    }
    let _ = std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755));
    if std::fs::rename(&exe, &old).is_err() {
        return false;
    }
    if std::fs::rename(&new, &exe).is_err() {
        let _ = std::fs::rename(&old, &exe);
        return false;
    }
    let _ = std::fs::remove_file(&rollback);
    update_log(dir, &format!("{} : {} → {}", if back { "version choisie installée" } else { "mise à jour installée" }, env!("CARGO_PKG_VERSION"), found.map(|v| format!("{}.{}.{}", v.0, v.1, v.2)).unwrap_or_default()));
    let args: Vec<String> = std::env::args().skip(1).filter(|a| a != "--after-update").collect();
    std::process::Command::new(&exe).args(args).arg("--after-update").spawn().is_ok()
}

fn update_log(app_dir: &Path, line: &str) {
    use std::io::Write;
    let path = env_dir("LOCALAPPDATA", ".").join("RustNgo").join("debug.log");
    let _ = app_dir;
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{ms}] {line}");
    }
}

pub fn wait_previous_webviews(_data: &Path) {}

/// Une seule fenêtre RustNgo : si une autre répond déjà sur sa prise locale, on lui passe la main.
pub fn single_instance() -> bool {
    let after_update = std::env::args().any(|a| a == "--after-update");
    let mut tries = if after_update { 100 } else { 1 };
    loop {
        if std::os::unix::net::UnixStream::connect(super::default_browser::socket_path()).is_err() {
            return true;
        }
        tries -= 1;
        if tries == 0 {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Décodage vidéo matériel : laissé au moteur (GStreamer) sous Linux.
pub fn hw_video_decode() -> (bool, bool) {
    (true, true)
}

pub enum MenuItem {
    Item { id: u32, label: String, enabled: bool, checked: bool },
    Sep,
    Sub { label: String, items: Vec<MenuItem> },
}

/// Libellé de menu traduit (la partie après une tabulation est le raccourci : gardée telle quelle).
fn menu_label(s: &str) -> String {
    match s.split_once('\t') {
        Some((a, b)) => {
            let t = rustngo::i18n::tr(s);
            if t != s {
                t
            } else {
                format!("{}\t{}", rustngo::i18n::tr(a), b)
            }
        }
        None => rustngo::i18n::tr(s),
    }
}

impl MenuItem {
    pub fn new(id: u32, label: &str) -> Self {
        MenuItem::Item { id, label: menu_label(label), enabled: true, checked: false }
    }
    pub fn when(id: u32, label: &str, enabled: bool) -> Self {
        MenuItem::Item { id, label: menu_label(label), enabled, checked: false }
    }
    pub fn check(id: u32, label: &str, checked: bool) -> Self {
        MenuItem::Item { id, label: menu_label(label), enabled: true, checked }
    }
}

/// Menu contextuel GTK à la position (x, y) de la zone des vues, en pixels physiques.
/// Renvoie l'identifiant choisi (0 si rien).
pub fn popup_menu(_hwnd: isize, x: i32, y: i32, items: &[MenuItem]) -> u32 {
    use std::cell::Cell;
    use std::rc::Rc;
    let Some((win, area)) = MAIN.with(|m| m.borrow().clone()) else { return 0 };
    let chosen = Rc::new(Cell::new(0u32));
    fn build(items: &[MenuItem], chosen: &Rc<Cell<u32>>) -> gtk::Menu {
        let m = gtk::Menu::new();
        for it in items {
            match it {
                MenuItem::Item { id, label, enabled, checked } => {
                    let w: gtk::MenuItem = if *checked {
                        let c = gtk::CheckMenuItem::with_label(label);
                        c.set_active(true);
                        c.upcast()
                    } else {
                        gtk::MenuItem::with_label(label)
                    };
                    w.set_sensitive(*enabled);
                    let (c, id) = (chosen.clone(), *id);
                    w.connect_activate(move |_| c.set(id));
                    m.append(&w);
                }
                MenuItem::Sep => m.append(&gtk::SeparatorMenuItem::new()),
                MenuItem::Sub { label, items } => {
                    let w = gtk::MenuItem::with_label(label);
                    w.set_submenu(Some(&build(items, chosen)));
                    m.append(&w);
                }
            }
        }
        m.show_all();
        m
    }
    let menu = build(items, &chosen);
    let scale = area.scale_factor().max(1);
    let (lx, ly) = (x / scale, y / scale);
    let (wx, wy) = area.translate_coordinates(&win, lx, ly).unwrap_or((lx, ly));
    let Some(gw) = win.window() else { return 0 };
    let main_loop = glib::MainLoop::new(None, false);
    {
        let l = main_loop.clone();
        // l'élément choisi est activé juste après la fermeture du menu : on attend un tour
        menu.connect_deactivate(move |_| {
            let l = l.clone();
            glib::idle_add_local_once(move || l.quit());
        });
    }
    menu.set_attach_widget(Some(&win));
    menu.popup_at_rect(&gw, &gtk::gdk::Rectangle::new(wx, wy, 1, 1), gtk::gdk::Gravity::NorthWest, gtk::gdk::Gravity::NorthWest, None);
    if menu.is_visible() {
        main_loop.run();
    }
    let r = chosen.get();
    unsafe { menu.destroy() };
    r
}

pub fn set_clipboard_text(text: &str) -> bool {
    let cb = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
    cb.set_text(text);
    cb.store();
    true
}

/// Thème sombre demandé par le bureau (GNOME, KDE via GTK…).
pub fn windows_dark() -> bool {
    if let Ok(t) = std::env::var("GTK_THEME") {
        if t.to_ascii_lowercase().contains("dark") {
            return true;
        }
    }
    if let Ok(o) = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "color-scheme"]).output() {
        if String::from_utf8_lossy(&o.stdout).contains("prefer-dark") {
            return true;
        }
    }
    gtk::Settings::default().and_then(|s| s.gtk_theme_name()).map(|n| n.to_ascii_lowercase().contains("dark")).unwrap_or(false)
}

pub fn downloads_dir() -> PathBuf {
    glib::user_special_dir(glib::UserDirectory::Downloads).unwrap_or_else(|| env_dir("USERPROFILE", ".").join("Downloads"))
}

pub fn local_stamp() -> String {
    glib::DateTime::now_local().ok().and_then(|d| d.format("%Y-%m-%d %H-%M-%S").ok()).map(|s| s.to_string()).unwrap_or_default()
}

pub fn set_clipboard_image(_w: usize, _height: usize, _bgra: &[u8], png: &[u8]) -> bool {
    let Some(pb) = pixbuf_from(png) else { return false };
    let cb = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
    cb.set_image(&pb);
    cb.store();
    true
}

fn pixbuf_from(bytes: &[u8]) -> Option<gtk::gdk_pixbuf::Pixbuf> {
    let l = gtk::gdk_pixbuf::PixbufLoader::new();
    l.write(bytes).ok()?;
    l.close().ok()?;
    let pb = l.pixbuf()?;
    Some(pb.apply_embedded_orientation().unwrap_or(pb))
}

/// Choix d'un fichier (boîte de dialogue du bureau). `types` : (nom, « *.jpg;*.png »).
pub fn pick_file(_hwnd: isize, title: &str, types: &[(&str, &str)]) -> Option<PathBuf> {
    let parent = main_window();
    let d = gtk::FileChooserNative::new(Some(title), parent.as_ref(), gtk::FileChooserAction::Open, Some("Ouvrir"), Some("Annuler"));
    for (name, pats) in types {
        let f = gtk::FileFilter::new();
        f.set_name(Some(name));
        for p in pats.split(';') {
            f.add_pattern(p.trim());
            f.add_pattern(&p.trim().to_ascii_uppercase());
        }
        d.add_filter(f);
    }
    let r = if d.run() == gtk::ResponseType::Accept { d.filename() } else { None };
    d.destroy();
    r
}

/// Ordinateur portable sur batterie ?
pub fn on_battery() -> bool {
    let Ok(rd) = std::fs::read_dir("/sys/class/power_supply") else { return false };
    let mut has_mains = false;
    for e in rd.flatten() {
        let p = e.path();
        let kind = std::fs::read_to_string(p.join("type")).unwrap_or_default();
        if kind.trim() == "Mains" {
            has_mains = true;
            if std::fs::read_to_string(p.join("online")).map(|s| s.trim() == "1").unwrap_or(false) {
                return false;
            }
        }
    }
    has_mains
}

/// Réduit une image (JPEG/PNG/WebP…) aux dimensions données et la renvoie en JPEG.
pub fn reencode_jpeg(bytes: &[u8], max_w: u32, max_h: u32) -> Option<Vec<u8>> {
    let pb = pixbuf_from(bytes)?;
    let (sw, sh) = (pb.width().max(1) as f64, pb.height().max(1) as f64);
    let k = (max_w as f64 / sw).min(max_h as f64 / sh).min(1.0);
    let (tw, th) = ((sw * k).round().max(1.0) as i32, (sh * k).round().max(1.0) as i32);
    let small = if k < 1.0 { pb.scale_simple(tw, th, gtk::gdk_pixbuf::InterpType::Hyper)? } else { pb };
    small.save_to_bufferv("jpeg", &[("quality", "88")]).ok()
}

/// Image décodée en BGRA (copie d'écran, presse-papiers).
pub fn decode_bgra(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let pb = pixbuf_from(bytes)?;
    let pb = if pb.has_alpha() { pb } else { pb.add_alpha(false, 0, 0, 0).ok()? };
    let (w, h, stride) = (pb.width() as usize, pb.height() as usize, pb.rowstride() as usize);
    let data = pb.read_pixel_bytes();
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = &data[y * stride..y * stride + w * 4];
        for px in row.chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    Some((w, h, out))
}

// ------------------------------------------------------------------ barre des tâches (Windows seulement)

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Progress {
    None,
    Indeterminate,
    Normal(u64, u64),
    Paused(u64, u64),
}

pub fn taskbar_progress(_hwnd: isize, _p: Progress) {}

pub fn flash_taskbar(_hwnd: isize) {}

/// Langue de la session (LC_ALL, LC_MESSAGES, LANG ; « C » ou vide : rien).
pub fn system_lang() -> String {
    for k in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(v) = std::env::var(k) {
            let v = v.split(':').next().unwrap_or("").to_string();
            if !v.is_empty() && v != "C" && v != "POSIX" && !v.starts_with("C.") {
                return v;
            }
        }
    }
    String::new()
}

/// Ce que RustNgo sait de l'affichage au démarrage (session, XWayland, pilote NVIDIA).
pub fn display_machine() -> rustngo::affichage::Machine {
    let backend = std::env::var("GDK_BACKEND").unwrap_or_default();
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let wayland = (std::env::var_os("WAYLAND_DISPLAY").is_some() || session == "wayland") && !backend.starts_with("x11");
    rustngo::affichage::Machine {
        wayland,
        xwayland: std::env::var_os("DISPLAY").is_some(),
        nvidia: std::path::Path::new("/proc/driver/nvidia/version").exists(),
    }
}
