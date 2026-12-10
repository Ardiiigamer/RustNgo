//! RustNgo navigateur par défaut : inscription auprès de Windows (compte courant, sans droits
//! administrateur), ouverture des liens transmis par Windows, et relais vers la fenêtre déjà ouverte.
//! Windows ne laisse aucun programme se désigner lui-même par défaut : l'utilisateur confirme
//! dans Paramètres > Applications par défaut, que RustNgo ouvre directement.

use super::sys::h;
use super::systools::{read_string, write_string};
use super::Ev;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::FromRawHandle;
use std::path::Path;
use std::time::Duration;
use tao::event_loop::EventLoopProxy;
use windows::Win32::Foundation::{GetLastError, HLOCAL, LocalFree, ERROR_PIPE_CONNECTED};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{FlushFileBuffers, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::{SHChangeNotify, ShellExecuteW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const APP: &str = "RustNgo";
const PROG_URL: &str = "RustNgoURL";
const PROG_HTML: &str = "RustNgoHTML";
const CLIENT: &str = r"Software\Clients\StartMenuInternet\RustNgo";
const OPEN_PIPE: &str = r"\\.\pipe\rustngo-ouvrir";
const FILE_TYPES: &[&str] = &[".htm", ".html", ".shtml", ".xhtml", ".svg", ".pdf"];

/// Inscrit RustNgo comme navigateur possible (protocoles http/https, pages web et PDF).
pub fn register(exe: &Path) -> bool {
    let exe = exe.to_string_lossy().to_string();
    let open = format!("\"{exe}\" \"%1\"");
    let icon = format!("\"{exe}\",0");
    let cu = HKEY_CURRENT_USER;
    let mut ok = true;
    // Types de documents (ProgID)
    for (prog, label, url) in [(PROG_URL, "Lien web RustNgo", true), (PROG_HTML, "Document web RustNgo", false)] {
        let base = format!(r"Software\Classes\{prog}");
        ok &= write_string(cu, &base, "", label);
        if url {
            ok &= write_string(cu, &base, "URL Protocol", "");
        }
        ok &= write_string(cu, &format!(r"{base}\DefaultIcon"), "", &icon);
        ok &= write_string(cu, &format!(r"{base}\shell\open\command"), "", &open);
        ok &= write_string(cu, &format!(r"{base}\Application"), "ApplicationName", APP);
        ok &= write_string(cu, &format!(r"{base}\Application"), "ApplicationIcon", &icon);
    }
    // Fiche « navigateur » et ses capacités
    ok &= write_string(cu, CLIENT, "", APP);
    ok &= write_string(cu, &format!(r"{CLIENT}\DefaultIcon"), "", &icon);
    ok &= write_string(cu, &format!(r"{CLIENT}\shell\open\command"), "", &format!("\"{exe}\""));
    let caps = format!(r"{CLIENT}\Capabilities");
    ok &= write_string(cu, &caps, "ApplicationName", APP);
    ok &= write_string(cu, &caps, "ApplicationIcon", &icon);
    ok &= write_string(cu, &caps, "ApplicationDescription", "Navigateur léger avec bloqueur de pubs intégré");
    ok &= write_string(cu, &format!(r"{caps}\StartMenu"), "StartMenuInternet", APP);
    for scheme in ["http", "https"] {
        ok &= write_string(cu, &format!(r"{caps}\URLAssociations"), scheme, PROG_URL);
    }
    for ext in FILE_TYPES {
        ok &= write_string(cu, &format!(r"{caps}\FileAssociations"), ext, PROG_HTML);
        // apparaît dans « Ouvrir avec »
        ok &= write_string(cu, &format!(r"Software\Classes\{ext}\OpenWithProgids"), PROG_HTML, "");
    }
    ok &= write_string(cu, r"Software\RegisteredApplications", APP, &caps);
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    ok
}

pub fn is_registered() -> bool {
    read_string(HKEY_CURRENT_USER, r"Software\RegisteredApplications", APP).is_some()
}

/// RustNgo est-il le navigateur choisi pour les liens https ?
pub fn is_default() -> bool {
    read_string(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice", "ProgId")
        .map(|p| p == PROG_URL)
        .unwrap_or(false)
}

/// Tient l'inscription à jour (le dossier de RustNgo peut avoir changé).
pub fn refresh(exe: &Path) {
    if !is_registered() {
        return;
    }
    let want = format!("\"{}\" \"%1\"", exe.to_string_lossy());
    if read_string(HKEY_CURRENT_USER, &format!(r"Software\Classes\{PROG_URL}\shell\open\command"), "").as_deref() != Some(want.as_str()) {
        register(exe);
    }
}

/// Ouvre la page de Windows où l'on choisit le navigateur par défaut (directement sur RustNgo sous Windows 11).
pub fn open_settings() {
    unsafe {
        let r = ShellExecuteW(None, &h("open"), &h("ms-settings:defaultapps?registeredAppUser=RustNgo"), None, None, SW_SHOWNORMAL);
        if (r.0 as isize) <= 32 {
            ShellExecuteW(None, &h("open"), &h("ms-settings:defaultapps"), None, None, SW_SHOWNORMAL);
        }
    }
}

/// Adresse à ouvrir d'après la ligne de commande : lien web, ou fichier local transformé en file:///.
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
        let s = p.to_string_lossy().replace('\\', "/");
        let enc: String = s
            .chars()
            .map(|c| match c {
                ' ' => "%20".to_string(),
                '#' => "%23".to_string(),
                '%' => "%25".to_string(),
                '?' => "%3F".to_string(),
                c => c.to_string(),
            })
            .collect();
        return Some(format!("file:///{enc}"));
    }
    // autre texte : laissé à la barre d'adresse (recherche)
    Some(a.to_string())
}

pub fn cli_targets() -> Vec<String> {
    std::env::args().skip(1).filter_map(|a| super::task_arg(&a).or_else(|| cli_target(&a))).collect()
}

/// Deuxième lancement (lien cliqué ailleurs) : on transmet les adresses à la fenêtre déjà ouverte.
pub fn send_to_running(urls: &[String]) -> bool {
    if urls.is_empty() {
        return true;
    }
    for _ in 0..30 {
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(OPEN_PIPE) {
            let mut msg = String::new();
            for u in urls {
                msg.push_str(&u.replace(['\r', '\n'], ""));
                msg.push('\n');
            }
            return f.write_all(msg.as_bytes()).is_ok();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Fenêtre principale : écoute les adresses envoyées par les lancements suivants.
pub fn start_server(proxy: EventLoopProxy<Ev>) {
    std::thread::spawn(move || loop {
        let handle = unsafe {
            // seuls ton compte et le système peuvent écrire dans ce canal ; aucun accès réseau
            let mut psd = PSECURITY_DESCRIPTOR::default();
            let sddl = windows::core::HSTRING::from("D:P(A;;GA;;;OW)(A;;GA;;;SY)");
            let have_sd = ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut psd, None).is_ok();
            let sa = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: psd.0,
                bInheritHandle: false.into(),
            };
            let h = CreateNamedPipeW(
                &windows::core::HSTRING::from(OPEN_PIPE),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                16 * 1024,
                0,
                if have_sd { Some(&sa) } else { None },
            );
            if have_sd {
                let _ = LocalFree(Some(HLOCAL(psd.0)));
            }
            h
        };
        if handle.is_invalid() {
            std::thread::sleep(Duration::from_secs(3));
            continue;
        }
        let connected = unsafe { ConnectNamedPipe(handle, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED };
        let file = unsafe { File::from_raw_handle(handle.0) };
        if connected {
            let mut urls = Vec::new();
            for line in BufReader::new(&file).lines().map_while(Result::ok).take(20) {
                let u = line.trim().to_string();
                if !u.is_empty() && u.len() < 8192 {
                    urls.push(u);
                }
            }
            if !urls.is_empty() {
                let _ = proxy.send_event(Ev::OpenUrls(urls));
            }
            unsafe {
                let _ = FlushFileBuffers(handle);
                let _ = DisconnectNamedPipe(handle);
            }
        }
        drop(file);
    });
}
