//! Fonctions Windows de base (fichiers, ouverture, téléchargement HTTP, hasard).

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::UI::Shell::{
    SHFileOperationW, ShellExecuteW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW,
};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK, SW_SHOWNORMAL};

pub fn h(s: &str) -> HSTRING {
    HSTRING::from(s)
}

/// Télécharge une URL dans un fichier (API Windows, aucune dépendance TLS à embarquer).
pub fn download_url(url: &str, dest: &Path) -> bool {
    let _ = std::fs::remove_file(dest);
    unsafe {
        windows::Win32::System::Com::Urlmon::URLDownloadToFileW(None, &h(url), &HSTRING::from(dest.as_os_str()), 0, None).is_ok()
    }
}

/// Supprime un fichier : vers la Corbeille (récupérable) ou définitivement.
pub fn delete_file(path: &Path, recycle: bool) -> bool {
    if !path.exists() {
        return true;
    }
    if !recycle {
        return std::fs::remove_file(path).is_ok();
    }
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.push(0);
    from.push(0); // double zéro final exigé par SHFileOperation
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0 | FOF_NOERRORUI.0) as u16,
        ..Default::default()
    };
    unsafe { SHFileOperationW(&mut op) == 0 && !path.exists() }
}

pub fn open_path(path: &str) {
    unsafe {
        ShellExecuteW(None, &h("open"), &h(path), None, None, SW_SHOWNORMAL);
    }
}

pub fn show_in_folder(path: &str) {
    if Path::new(path).exists() {
        let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{path}")).spawn();
    } else if let Some(dir) = Path::new(path).parent() {
        open_path(&dir.to_string_lossy());
    }
}

pub fn error_box(title: &str, text: &str) {
    unsafe {
        MessageBoxW(None, &h(text), &h(title), MB_OK | MB_ICONERROR);
    }
}

/// Jeton aléatoire (générateur cryptographique de Windows).
pub fn random_token() -> String {
    let mut buf = [0u8; 32];
    unsafe {
        let _ = windows::Win32::Security::Cryptography::BCryptGenRandom(
            None,
            &mut buf,
            windows::Win32::Security::Cryptography::BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        );
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn env_dir(var: &str, fallback: &str) -> std::path::PathBuf {
    std::env::var_os(var).map(Into::into).unwrap_or_else(|| fallback.into())
}

/// Mise à jour en place : si « RustNgo.new.exe » est présent à côté du programme, on l'installe
/// et on relance. Renvoie vrai si le processus actuel doit s'arrêter.
/// Marqueur de version lisible dans le fichier .exe (sert à comparer deux versions sur le disque).
pub static VERSION_MARK: &str = concat!("RUSTNGO-VERSION=", env!("CARGO_PKG_VERSION"), ";");

fn parse_version(v: &str) -> (u32, u32, u32) {
    let mut it = v.split('.').map(|x| x.trim().parse::<u32>().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

/// Version inscrite dans un RustNgo.exe sur le disque (None : version trop ancienne pour en avoir).
fn file_version(path: &std::path::Path) -> Option<(u32, u32, u32)> {
    let data = std::fs::read(path).ok()?;
    let pat = b"RUSTNGO-VERSION=";
    let i = data.windows(pat.len()).position(|w| w == pat)?;
    let rest = &data[i + pat.len()..(i + pat.len() + 20).min(data.len())];
    let end = rest.iter().position(|&b| b == b';')?;
    Some(parse_version(std::str::from_utf8(&rest[..end]).ok()?))
}

/// Mise à jour au démarrage :
/// - lancé depuis « RustNgo.new.exe » : il prend la place de RustNgo.exe ;
/// - « RustNgo.new.exe » plus récent à côté : il remplace RustNgo.exe ;
/// - fichier de mise à jour identique ou plus ancien : supprimé (nettoyage).
pub fn apply_pending_update() -> bool {
    let _ = std::hint::black_box(VERSION_MARK);
    let Ok(exe) = std::env::current_exe() else { return false };
    let Some(dir) = exe.parent() else { return false };
    let main = dir.join("RustNgo.exe");
    let new = dir.join("RustNgo.new.exe");
    let old = dir.join("RustNgo.old.exe");
    let _ = std::fs::remove_file(&old);
    let args: Vec<String> = std::env::args().skip(1).filter(|a| a != "--after-update").collect();
    let me = exe.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();

    if me == "rustngo.new.exe" {
        // On tourne depuis le fichier de mise à jour : il devient le programme principal.
        if main.exists() && std::fs::rename(&main, &old).is_err() {
            return false;
        }
        if std::fs::rename(&exe, &main).is_err() {
            let _ = std::fs::rename(&old, &main);
            return false;
        }
        return std::process::Command::new(&main).args(args).arg("--after-update").spawn().is_ok();
    }

    if !new.exists() {
        return false;
    }
    let current = parse_version(env!("CARGO_PKG_VERSION"));
    match file_version(&new) {
        Some(v) if v > current => {}
        _ => {
            // déjà installé (ou plus ancien) : on range
            let _ = std::fs::remove_file(&new);
            return false;
        }
    }
    if std::fs::rename(&exe, &old).is_err() {
        return false;
    }
    if std::fs::rename(&new, &exe).is_err() {
        let _ = std::fs::rename(&old, &exe);
        return false;
    }
    std::process::Command::new(&exe).args(args).arg("--after-update").spawn().is_ok()
}

/// Une seule fenêtre RustNgo : si une autre est déjà ouverte, on la ramène au premier plan.
pub fn single_instance() -> bool {
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let after_update = std::env::args().any(|a| a == "--after-update");
    unsafe {
        let mut tries = if after_update { 50 } else { 1 };
        loop {
            let m = CreateMutexW(None, true, &h("Local\\RustNgo-une-seule-fenetre"));
            if m.is_err() || GetLastError() != ERROR_ALREADY_EXISTS {
                std::mem::forget(m); // garde le verrou jusqu'à la fermeture
                return true;
            }
            if let Ok(hm) = m {
                let _ = windows::Win32::Foundation::CloseHandle(hm);
            }
            tries -= 1;
            if tries == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        unsafe extern "system" fn find(hwnd: HWND, _: LPARAM) -> windows::core::BOOL {
            let mut buf = [0u16; 512];
            let n = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
            let title = String::from_utf16_lossy(&buf[..n]);
            if title.ends_with("— RustNgo") || title == "RustNgo" {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                    let _ = SetForegroundWindow(hwnd);
                }
                return false.into();
            }
            true.into()
        }
        let _ = EnumWindows(Some(find), LPARAM(0));
        false
    }
}
