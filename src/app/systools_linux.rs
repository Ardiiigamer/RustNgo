//! Linux : outils du panneau Système (mémoire, disque, processus, démarrage, corbeille).
//! Ce qui n'existe que sous Windows (modes d'alimentation, mode jeu, points de restauration)
//! s'annonce indisponible.

#![allow(dead_code)]

use serde::Serialize;
use std::path::PathBuf;

#[derive(Serialize)]
pub struct StartupItem {
    pub source: String,
    pub source_label: String,
    pub name: String,
    pub command: String,
    pub enabled: bool,
    pub admin: bool,
}

fn autostart_dir() -> PathBuf {
    super::sys::env_dir("APPDATA", ".").join("autostart")
}

/// Programmes lancés à l'ouverture de session (~/.config/autostart).
pub fn startup_items() -> Vec<StartupItem> {
    let Ok(rd) = std::fs::read_dir(autostart_dir()) else { return vec![] };
    let mut out: Vec<StartupItem> = rd
        .flatten()
        .filter(|e| e.path().extension().map(|x| x == "desktop").unwrap_or(false))
        .filter_map(|e| {
            let text = std::fs::read_to_string(e.path()).ok()?;
            let field = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim().to_string());
            let file = e.file_name().to_string_lossy().to_string();
            let hidden = field("Hidden").map(|v| v == "true").unwrap_or(false) || field("X-GNOME-Autostart-enabled").map(|v| v == "false").unwrap_or(false);
            Some(StartupItem {
                source: "autostart".into(),
                source_label: "Démarrage de la session".into(),
                name: field("Name").unwrap_or_else(|| file.trim_end_matches(".desktop").to_string()),
                command: file,
                enabled: !hidden,
                admin: false,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn startup_needs_admin(_source: &str) -> bool {
    false
}

/// Active ou coupe un programme au démarrage (clé « Hidden » de son fichier .desktop).
pub fn set_startup(_source: &str, name: &str, enable: bool) -> bool {
    let Ok(rd) = std::fs::read_dir(autostart_dir()) else { return false };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let file = e.file_name().to_string_lossy().to_string();
        let shown = text.lines().find_map(|l| l.strip_prefix("Name=")).map(|v| v.trim().to_string()).unwrap_or_default();
        if shown != name && file != name {
            continue;
        }
        let mut lines: Vec<String> = text.lines().filter(|l| !l.starts_with("Hidden=") && !l.starts_with("X-GNOME-Autostart-enabled=")).map(String::from).collect();
        if !enable {
            let at = lines.iter().position(|l| l.trim() == "[Desktop Entry]").map(|i| i + 1).unwrap_or(lines.len());
            lines.insert(at, "Hidden=true".into());
        }
        return std::fs::write(&p, lines.join("\n") + "\n").is_ok();
    }
    false
}

pub fn power_plans() -> (Vec<(String, String)>, String) {
    (Vec::new(), String::new())
}

pub fn set_power_plan(_guid: &str) -> bool {
    false
}

pub fn lean_visuals() -> bool {
    false
}

pub fn set_lean_visuals(_lean: bool) {}

pub fn game_mode() -> bool {
    false
}

pub fn set_game_mode(_on: bool) -> bool {
    false
}

fn meminfo(key: &str) -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix(key).map(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().unwrap_or(0))))
        .unwrap_or(0)
        * 1024
}

/// (mémoire totale, mémoire disponible, pourcentage utilisé)
pub fn memory() -> (u64, u64, u32) {
    let (total, avail) = (meminfo("MemTotal:"), meminfo("MemAvailable:"));
    let load = if total > 0 { (100 - avail * 100 / total) as u32 } else { 0 };
    (total, avail, load)
}

/// (espace libre, taille) du disque qui contient le dossier personnel.
pub fn disk(_root: &str) -> (u64, u64) {
    let home = super::sys::env_dir("USERPROFILE", "/");
    let out = std::process::Command::new("df").args(["-B1", "--output=avail,size"]).arg(&home).output();
    let Ok(o) = out else { return (0, 0) };
    let text = String::from_utf8_lossy(&o.stdout);
    let nums: Vec<u64> = text.lines().nth(1).unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
    (nums.first().copied().unwrap_or(0), nums.get(1).copied().unwrap_or(0))
}

/// Programmes qui prennent le plus de mémoire : (nom, octets, nombre de processus).
pub fn top_processes(n: usize) -> Vec<(String, u64, u32)> {
    let page = 4096u64;
    let mut by: std::collections::HashMap<String, (u64, u32)> = std::collections::HashMap::new();
    if let Ok(rd) = std::fs::read_dir("/proc") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let comm = std::fs::read_to_string(e.path().join("comm")).unwrap_or_default().trim().to_string();
            let rss = std::fs::read_to_string(e.path().join("statm")).ok().and_then(|t| t.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok())).unwrap_or(0) * page;
            if comm.is_empty() || rss == 0 {
                continue;
            }
            let ent = by.entry(comm).or_insert((0, 0));
            ent.0 += rss;
            ent.1 += 1;
        }
    }
    let mut v: Vec<(String, u64, u32)> = by.into_iter().map(|(k, (b, c))| (k, b, c)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(n);
    v
}

fn trash_dir() -> PathBuf {
    super::sys::env_dir("LOCALAPPDATA", ".").join("Trash")
}

fn dir_size(p: &std::path::Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(p) else { return 0 };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| dir_size(&e.path())).sum()).unwrap_or(0)
}

/// Corbeille : (taille, nombre d'éléments).
pub fn recycle_bin() -> (u64, i64) {
    let files = trash_dir().join("files");
    let n = std::fs::read_dir(&files).map(|rd| rd.count() as i64).unwrap_or(0);
    (dir_size(&files), n)
}

/// Vide la corbeille (à la demande de l'utilisateur, depuis le panneau Système).
pub fn empty_recycle_bin() -> bool {
    let t = trash_dir();
    let mut ok = true;
    for sub in ["files", "info"] {
        if let Ok(rd) = std::fs::read_dir(t.join(sub)) {
            for e in rd.flatten() {
                let p = e.path();
                let r = if p.is_dir() && !p.is_symlink() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
                ok &= r.is_ok();
            }
        }
    }
    ok
}

pub fn run_elevated(_exe: &str, _params: &str) -> Result<u32, String> {
    Err("Indisponible sous Linux.".into())
}

pub fn self_exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| "RustNgo".into())
}

pub fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<String> {
    if s.len() % 2 != 0 {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect();
    String::from_utf8(bytes?).ok()
}

pub fn create_restore_point() -> Result<(), String> {
    Err("Les points de restauration sont propres à Windows.".into())
}

/// Ouvre une adresse web ou un fichier (les réglages de Windows « ms-settings: » sont ignorés).
pub fn open_uri(uri: &str) {
    if uri.starts_with("http") || uri.starts_with('/') || uri.starts_with("file:") {
        super::sys::open_path(uri);
    }
}
