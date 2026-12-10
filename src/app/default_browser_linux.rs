//! Linux : RustNgo comme navigateur par défaut (fichier .desktop + xdg-settings), et liens passés
//! à la fenêtre déjà ouverte par une prise locale (dossier d'exécution privé de l'utilisateur).

#![allow(dead_code)]

use super::Ev;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tao::event_loop::EventLoopProxy;

const DESKTOP: &str = "rustngo.desktop";

pub fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_dir()).unwrap_or_else(rustngo::mcp::config_dir);
    dir.join("rustngo-ouvrir.sock")
}

fn applications_dir() -> PathBuf {
    super::sys::env_dir("LOCALAPPDATA", ".").join("applications")
}

/// Icône de RustNgo pour le menu des applications.
fn icon_path() -> PathBuf {
    super::sys::env_dir("LOCALAPPDATA", ".").join("icons").join("hicolor").join("256x256").join("apps").join("rustngo.png")
}

/// Fichier .desktop : RustNgo apparaît dans le menu et peut ouvrir les liens web.
pub fn register(exe: &Path) -> bool {
    let icon = icon_path();
    if let Some(dir) = icon.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&icon, super::ICON_PNG_256);
    let exe = exe.to_string_lossy().replace('"', "");
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=RustNgo\nGenericName=Navigateur web\nComment=Navigateur léger avec bloqueur de pubs intégré\nExec=\"{exe}\" %U\nIcon={}\nTerminal=false\nCategories=Network;WebBrowser;\nMimeType=text/html;application/xhtml+xml;x-scheme-handler/http;x-scheme-handler/https;\nStartupWMClass=RustNgo\nStartupNotify=true\n",
        icon.to_string_lossy()
    );
    let dir = applications_dir();
    let _ = std::fs::create_dir_all(&dir);
    let ok = std::fs::write(dir.join(DESKTOP), text).is_ok();
    let _ = std::process::Command::new("update-desktop-database").arg(&dir).status();
    ok
}

pub fn is_registered() -> bool {
    applications_dir().join(DESKTOP).exists()
}

pub fn is_default() -> bool {
    std::process::Command::new("xdg-settings")
        .args(["get", "default-web-browser"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == DESKTOP)
        .unwrap_or(false)
}

/// Le programme a changé de place : le fichier .desktop suit.
pub fn refresh(exe: &Path) {
    if !is_registered() {
        return;
    }
    let text = std::fs::read_to_string(applications_dir().join(DESKTOP)).unwrap_or_default();
    if !text.contains(&format!("Exec=\"{}\"", exe.to_string_lossy())) {
        register(exe);
    }
}

/// Sous Linux, pas d'écran de réglages à ouvrir : RustNgo devient directement le navigateur par défaut.
pub fn open_settings() {
    if let Ok(exe) = std::env::current_exe() {
        register(&exe);
    }
    let _ = std::process::Command::new("xdg-settings").args(["set", "default-web-browser", DESKTOP]).status();
    for scheme in ["x-scheme-handler/http", "x-scheme-handler/https", "text/html"] {
        let _ = std::process::Command::new("xdg-mime").args(["default", DESKTOP, scheme]).status();
    }
}

pub fn cli_target(arg: &str) -> Option<String> {
    let a = arg.trim().trim_matches('"');
    if a.is_empty() || a.starts_with("--") {
        return None;
    }
    let low = a.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") || low.starts_with("file:") {
        return Some(a.to_string());
    }
    let p = Path::new(a);
    if p.is_absolute() && p.exists() {
        return gtk::glib::filename_to_uri(p, None).ok().map(|u| u.to_string());
    }
    Some(a.to_string())
}

pub fn cli_targets() -> Vec<String> {
    std::env::args().skip(1).filter_map(|a| super::task_arg(&a).or_else(|| cli_target(&a))).collect()
}

/// RustNgo est déjà ouvert : on lui passe les liens.
pub fn send_to_running(urls: &[String]) -> bool {
    for _ in 0..30 {
        if let Ok(mut s) = std::os::unix::net::UnixStream::connect(socket_path()) {
            let mut msg = String::new();
            for u in urls {
                msg.push_str(&u.replace(['\r', '\n'], ""));
                msg.push('\n');
            }
            // une ligne vide suffit à faire passer la fenêtre au premier plan
            if urls.is_empty() {
                msg.push('\n');
            }
            return s.write_all(msg.as_bytes()).is_ok();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Écoute les liens envoyés par un deuxième lancement de RustNgo.
pub fn start_server(proxy: EventLoopProxy<Ev>) {
    use std::os::unix::fs::PermissionsExt;
    let path = socket_path();
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = std::os::unix::net::UnixListener::bind(&path) else { return };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(conn) = conn else { continue };
            let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
            let mut urls = Vec::new();
            for line in BufReader::new(&conn).lines().map_while(Result::ok).take(20) {
                let u = line.trim().to_string();
                if !u.is_empty() && u.len() < 8192 {
                    urls.push(u);
                }
            }
            let _ = proxy.send_event(Ev::OpenUrls(urls));
        }
    });
}
