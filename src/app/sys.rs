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

/// Requête HTTP GET (WinINet, sans cache) : renvoie le code et le corps de la réponse.
/// Les en-têtes passés (clé d'API, par exemple) ne figurent ni dans l'adresse ni dans le cache.
pub fn http_get(url: &str, headers: &[(&str, &str)]) -> Result<(u16, String), String> {
    let (status, body) = http_get_bytes(url, headers, 8 * 1024 * 1024)?;
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}

/// Comme `http_get`, en octets bruts, avec une taille maximale. Pour les adresses choisies par
/// RustNgo lui-même (Google, Aviasales…) : les redirections sont suivies normalement.
pub fn http_get_bytes(url: &str, headers: &[(&str, &str)], max: usize) -> Result<(u16, Vec<u8>), String> {
    match fetch(url, headers, max, true)? {
        Fetch::Done(status, body) => Ok((status, body)),
        Fetch::Redirect(_) => Err("redirection inattendue".into()),
    }
}

/// Adresse donnée par une page (image de scan) : seulement l'Internet public. Chaque étape d'une
/// redirection est revérifiée, et le nom du serveur doit mener à une adresse publique : une page ne
/// peut pas faire lire à RustNgo ce qui se trouve sur le PC ou le réseau local (box, caméras, NAS…).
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

/// Session WinINet partagée par toutes les requêtes : les connexions déjà ouvertes (et leur
/// chiffrement négocié) resservent, au lieu d'une nouvelle poignée de main à chaque traduction.
fn session() -> Result<*mut core::ffi::c_void, String> {
    use windows::Win32::Networking::WinInet::*;
    static SESSION: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let agent = concat!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 RustNgo/", env!("CARGO_PKG_VERSION"));
    let s = *SESSION.get_or_init(|| unsafe {
        let s = InternetOpenW(&h(agent), INTERNET_OPEN_TYPE_PRECONFIG.0, PCWSTR::null(), PCWSTR::null(), 0);
        if !s.is_null() {
            let timeout: u32 = 20_000;
            for opt in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT, INTERNET_OPTION_SEND_TIMEOUT] {
                let _ = InternetSetOptionW(Some(s), opt, Some(&timeout as *const u32 as *const _), 4);
            }
        }
        s as usize
    });
    if s == 0 {
        Err("connexion impossible".into())
    } else {
        Ok(s as *mut core::ffi::c_void)
    }
}

fn fetch(url: &str, headers: &[(&str, &str)], max: usize, follow: bool) -> Result<Fetch, String> {
    use windows::Win32::Networking::WinInet::*;
    struct Handle(*mut core::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = InternetCloseHandle(self.0);
                }
            }
        }
    }
    let session = session()?;
    unsafe {
        let mut head: String = headers.iter().filter(|(k, v)| !k.is_empty() && !v.contains(['\r', '\n'])).map(|(k, v)| format!("{k}: {v}\r\n")).collect();
        if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("accept")) {
            head.push_str("Accept: application/json\r\n");
        }
        let head_w: Vec<u16> = head.encode_utf16().collect();
        let mut flags = INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_COOKIES | INTERNET_FLAG_NO_UI;
        if !follow {
            flags |= INTERNET_FLAG_NO_AUTO_REDIRECT;
        }
        let req = Handle(InternetOpenUrlW(session, &h(url), Some(&head_w), flags, None));
        if req.0.is_null() {
            return Err("serveur injoignable (connexion Internet ?)".into());
        }
        let mut status: u32 = 0;
        let mut len: u32 = 4;
        let _ = HttpQueryInfoW(req.0, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, Some(&mut status as *mut u32 as *mut _), &mut len, None);
        if !follow && matches!(status, 301 | 302 | 303 | 307 | 308) {
            let mut buf = vec![0u16; 2048];
            let mut blen: u32 = (buf.len() * 2) as u32;
            if HttpQueryInfoW(req.0, HTTP_QUERY_LOCATION, Some(buf.as_mut_ptr() as *mut _), &mut blen, None).is_ok() {
                let n = (blen as usize / 2).min(buf.len());
                return Ok(Fetch::Redirect(String::from_utf16_lossy(&buf[..n])));
            }
            return Err("redirection sans adresse".into());
        }
        let mut body = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut read: u32 = 0;
            if InternetReadFile(req.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut read).is_err() {
                return Err("réponse interrompue".into());
            }
            if read == 0 {
                break;
            }
            body.extend_from_slice(&buf[..read as usize]);
            if body.len() > max {
                return Err("réponse trop grande".into());
            }
        }
        Ok(Fetch::Done(status as u16, body))
    }
}

/// Empêche la mise en veille automatique du PC pendant un téléchargement (l'écran peut s'éteindre).
pub fn keep_awake(on: bool) {
    use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
    unsafe {
        let _ = SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS });
    }
}

/// Chiffre un secret pour le compte Windows de l'utilisateur (DPAPI) : illisible depuis un autre
/// compte ou un autre PC, même si le fichier est copié. Résultat en base64.
pub fn protect(secret: &str) -> Option<String> {
    use windows::Win32::Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    if secret.is_empty() {
        return None;
    }
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: secret.len() as u32, pbData: secret.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&input, &h("RustNgo"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(out.pbData as *mut _)));
        Some(rustngo::util::b64_encode(&bytes))
    }
}

/// Déchiffre un secret enregistré avec `protect`.
pub fn unprotect(b64: &str) -> Option<String> {
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let data = rustngo::util::b64_decode(b64)?;
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(out.pbData as *mut _)));
        String::from_utf8(bytes).ok()
    }
}

/// Lance un programme avec les droits d'administrateur : Windows demande l'accord de l'utilisateur.
pub fn run_elevated(exe: &str, args: &str) -> bool {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    let r = unsafe { ShellExecuteW(None, &h("runas"), &h(exe), &h(args), PCWSTR::null(), SW_HIDE) };
    r.0 as isize > 32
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
/// Nom du programme téléchargé, en attente d'installation (à côté de RustNgo.exe).
pub const NEW_EXE: &str = "RustNgo.new.exe";

pub static VERSION_MARK: &str = concat!("RUSTNGO-VERSION=", env!("CARGO_PKG_VERSION"), ";");

fn parse_version(v: &str) -> (u32, u32, u32) {
    let mut it = v.split('.').map(|x| x.trim().parse::<u32>().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

/// Version inscrite dans un RustNgo.exe sur le disque (None : version trop ancienne pour en avoir).
fn file_version(path: &std::path::Path) -> Option<(u32, u32, u32)> {
    let data = std::fs::read(path).ok()?;
    let pat = b"RUSTNGO-VERSION=";
    // Le motif apparaît aussi seul dans le programme (ici même) : on garde l'occurrence suivie d'un numéro « x.y.z; ».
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

/// Nouvelle version prête à côté du programme qui tourne (RustNgo.new.exe déposé, ou RustNgo.exe
/// déjà remplacé pendant que cette fenêtre restait ouverte) : son numéro, s'il est plus récent.
pub fn ready_update() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let current = parse_version(env!("CARGO_PKG_VERSION"));
    // un fichier n'est relu que s'il a changé depuis la dernière fois (date et taille)
    type Seen = std::collections::HashMap<std::path::PathBuf, (std::time::SystemTime, u64, Option<(u32, u32, u32)>)>;
    static SEEN: std::sync::OnceLock<std::sync::Mutex<Seen>> = std::sync::OnceLock::new();
    let seen = SEEN.get_or_init(|| std::sync::Mutex::new(Seen::new()));
    for name in ["RustNgo.new.exe", "RustNgo.exe"] {
        let p = dir.join(name);
        let Ok(meta) = std::fs::metadata(&p) else { continue };
        let stamp = (meta.modified().unwrap_or(std::time::UNIX_EPOCH), meta.len());
        let cached = seen.lock().ok().and_then(|m| m.get(&p).filter(|e| (e.0, e.1) == stamp).map(|e| e.2));
        let v = match cached {
            Some(v) => v,
            None => {
                let v = file_version(&p);
                if let Ok(mut m) = seen.lock() {
                    m.insert(p.clone(), (stamp.0, stamp.1, v));
                }
                v
            }
        };
        if let Some(v) = v.filter(|v| *v > current) {
            return Some(format!("{}.{}.{}", v.0, v.1, v.2));
        }
    }
    None
}

/// Redémarre sur la nouvelle version : le programme lancé prend la place quand cette fenêtre est fermée.
pub fn spawn_updated() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let Some(dir) = exe.parent() else { return false };
    std::process::Command::new(dir.join("RustNgo.exe")).arg("--after-update").spawn().is_ok()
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
    // anciennes versions mises de côté ; l'une peut être encore utilisée (passerelle « RustNgo.exe --mcp »
    // lancée par l'appli Claude) : on prend alors un autre nom
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if n.starts_with("rustngo.old") && n.ends_with(".exe") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let mut old = dir.join("RustNgo.old.exe");
    if old.exists() {
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        old = dir.join(format!("RustNgo.old-{ms}.exe"));
    }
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
        update_log(dir, &format!("mise à jour installée : {} (lancée depuis RustNgo.new.exe)", env!("CARGO_PKG_VERSION")));
        return std::process::Command::new(&main).args(args).arg("--after-update").spawn().is_ok();
    }

    if !new.exists() {
        return false;
    }
    let current = parse_version(env!("CARGO_PKG_VERSION"));
    let log = |line: &str| update_log(dir, line);
    // Fichier encore en cours d'examen (antivirus) : on réessaie un peu avant de conclure.
    let mut found = None;
    for _ in 0..10 {
        found = file_version(&new);
        if found.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    // retour à une version choisie par l'utilisateur (plus ancienne) : autorisé seulement avec ce repère,
    // posé par RustNgo quand on choisit une version dans les réglages
    let rollback = dir.join("RustNgo.retour");
    let back = rollback.exists();
    match found {
        Some(v) if v > current || (back && v != current) => {}
        Some(v) => {
            let _ = std::fs::remove_file(&rollback);
            // déjà installé (ou plus ancien) : on range
            log(&format!("mise à jour {}.{}.{} ignorée : déjà à jour", v.0, v.1, v.2));
            let _ = std::fs::remove_file(&new);
            return false;
        }
        None => {
            // illisible pour l'instant : on le garde pour le prochain lancement
            log("fichier de mise à jour illisible pour l'instant (antivirus ?) : gardé pour le prochain lancement");
            return false;
        }
    }
    if let Err(e) = std::fs::rename(&exe, &old) {
        log(&format!("mise à jour reportée : RustNgo.exe n'a pas pu être mis de côté ({e})"));
        return false;
    }
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        log(&format!("mise à jour reportée : le nouveau fichier n'a pas pu prendre sa place ({e})"));
        return false;
    }
    let _ = std::fs::remove_file(&rollback);
    log(&format!("{} : {} → {}", if back { "version choisie installée" } else { "mise à jour installée" }, env!("CARGO_PKG_VERSION"), found.map(|v| format!("{}.{}.{}", v.0, v.1, v.2)).unwrap_or_default()));
    std::process::Command::new(&exe).args(args).arg("--after-update").spawn().is_ok()
}

/// Trace des mises à jour dans le journal (dossier des données, à côté du dossier « app »).
fn update_log(app_dir: &std::path::Path, line: &str) {
    use std::io::Write;
    let path = app_dir.parent().unwrap_or(app_dir).join("debug.log");
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{ms}] {line}");
    }
}

/// Au démarrage, attend que les processus WebView2 de la session précédente soient fermés.
///
/// Sinon, après « Redémarrer » ou une réouverture rapide, la nouvelle fenêtre se raccroche à
/// ces processus en fin de vie : ils n'ont plus RustNgo pour parent, et le Gestionnaire des
/// tâches les range dans les processus en arrière-plan sous le seul nom « Microsoft Edge
/// WebView2 », sans dire qu'ils appartiennent à RustNgo.
pub fn wait_previous_webviews(data: &std::path::Path) {
    use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForMultipleObjects, WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    };
    let file = data.join("webview2.pids");
    let Ok(text) = std::fs::read_to_string(&file) else { return };
    // moment où la session précédente a noté ses processus : un processus né après n'est pas le sien
    let noted = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
    let _ = std::fs::remove_file(&file);
    let mut handles = Vec::new();
    for pid in text.lines().filter_map(|l| l.trim().parse::<u32>().ok()).filter(|&p| p != 0).take(32) {
        unsafe {
            let Ok(hp) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, false, pid)
                .or_else(|_| OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid))
            else {
                continue;
            };
            // le numéro a pu être repris par un autre programme : on ne garde que WebView2
            let mut buf = [0u16; 1024];
            let mut n = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(hp, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
            let name = String::from_utf16_lossy(&buf[..n as usize]).to_ascii_lowercase();
            if ok && name.ends_with("\\msedgewebview2.exe") && born_before(hp, noted) {
                handles.push(hp);
            } else {
                let _ = CloseHandle(hp);
            }
        }
    }
    if handles.is_empty() {
        return;
    }
    let t = std::time::Instant::now();
    let r = unsafe { WaitForMultipleObjects(&handles, true, 6000) };
    // encore là après 6 s (redémarrage d'une mise à jour, beaucoup d'onglets) : sans fenêtre RustNgo
    // pour les tenir, ils finiraient seuls dans les processus en arrière-plan et la nouvelle fenêtre
    // s'y raccrocherait. Ce sont ceux de RustNgo (même dossier de profil) : on les ferme.
    let mut closed = 0;
    if r == WAIT_TIMEOUT {
        for hp in &handles {
            unsafe {
                if WaitForSingleObject(*hp, 0) == WAIT_TIMEOUT && TerminateProcess(*hp, 0).is_ok() {
                    closed += 1;
                }
            }
        }
        if closed > 0 {
            unsafe {
                let _ = WaitForMultipleObjects(&handles, true, 2000);
            }
        }
    }
    for hp in &handles {
        unsafe {
            let _ = CloseHandle(*hp);
        }
    }
    let line = if r == WAIT_TIMEOUT {
        format!("démarrage : {} processus WebView2 de la session précédente encore ouverts après 6 s, {closed} fermé(s)", handles.len())
    } else {
        format!("démarrage : {} processus WebView2 de la session précédente fermés en {} ms", handles.len(), t.elapsed().as_millis())
    };
    use std::io::Write;
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data.join("debug.log")) {
        let _ = writeln!(f, "[{ms}] {line}");
    }
}

/// Le processus est-il né avant `noted` ? (un numéro repris par un autre programme est plus récent)
fn born_before(hp: windows::Win32::Foundation::HANDLE, noted: Option<std::time::SystemTime>) -> bool {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetProcessTimes;
    let Some(noted) = noted else { return false };
    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    if unsafe { GetProcessTimes(hp, &mut c, &mut e, &mut k, &mut u) }.is_err() {
        return false;
    }
    // FILETIME : centaines de nanosecondes depuis 1601
    let born = ((c.dwHighDateTime as u64) << 32 | c.dwLowDateTime as u64) / 10_000_000;
    let noted = noted.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() + 11_644_473_600).unwrap_or(0);
    born <= noted
}

/// Une seule fenêtre RustNgo : si une autre est déjà ouverte, on la ramène au premier plan.
pub fn single_instance() -> bool {
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let after_update = std::env::args().any(|a| a == "--after-update");
    unsafe {
        // après une mise à jour : l'ancienne fenêtre peut mettre quelques secondes à se fermer
        let mut tries = if after_update { 200 } else { 1 };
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


/// Formats vidéo que la carte graphique décode elle-même : (AV1, VP9).
/// En cas de doute (pas de carte, pilote absent), on répond « oui » pour ne rien bloquer.
pub fn hw_video_decode() -> (bool, bool) {
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::*;
    unsafe {
        let mut dev: Option<ID3D11Device> = None;
        if D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            windows::Win32::Foundation::HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            None,
        )
        .is_err()
        {
            return (true, true);
        }
        let Some(dev) = dev else { return (true, true) };
        let Ok(vd) = dev.cast::<ID3D11VideoDevice>() else { return (true, true) };
        let (mut av1, mut vp9) = (false, false);
        for i in 0..vd.GetVideoDecoderProfileCount() {
            if let Ok(g) = vd.GetVideoDecoderProfile(i) {
                if g == D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0 {
                    av1 = true;
                }
                if g == D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0 || g == D3D11_DECODER_PROFILE_VP9_VLD_10BIT_PROFILE2 {
                    vp9 = true;
                }
            }
        }
        (av1, vp9)
    }
}


// ---------------------------------------------------------------- Menus et presse-papiers

/// Ligne d'un menu contextuel natif.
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

/// Affiche un menu Windows au point (x, y) de la zone cliente de la fenêtre (pixels physiques) ;
/// renvoie l'identifiant choisi, 0 si le menu est fermé sans choix.
pub fn popup_menu(hwnd: isize, x: i32, y: i32, items: &[MenuItem]) -> u32 {
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe fn build(items: &[MenuItem]) -> Option<HMENU> {
        let m = unsafe { CreatePopupMenu() }.ok()?;
        for it in items {
            unsafe {
                match it {
                    MenuItem::Item { id, label, enabled, checked } => {
                        let mut f = MF_STRING;
                        if !*enabled {
                            f |= MF_GRAYED;
                        }
                        if *checked {
                            f |= MF_CHECKED;
                        }
                        // « & » souligne la lettre suivante dans un menu Windows : on le double
                        let _ = AppendMenuW(m, f, *id as usize, &h(&label.replace('&', "&&")));
                    }
                    MenuItem::Sep => {
                        let _ = AppendMenuW(m, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
                    }
                    MenuItem::Sub { label, items } => {
                        if let Some(sm) = build(items) {
                            let _ = AppendMenuW(m, MF_POPUP, sm.0 as usize, &h(&label.replace('&', "&&")));
                        }
                    }
                }
            }
        }
        Some(m)
    }
    unsafe {
        let hwnd = HWND(hwnd as _);
        let Some(m) = build(items) else { return 0 };
        let mut pt = POINT { x, y };
        let _ = ClientToScreen(hwnd, &mut pt);
        let _ = SetForegroundWindow(hwnd);
        let r = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, pt.x, pt.y, hwnd, None);
        let _ = DestroyMenu(m);
        r.0 as u32
    }
}

/// Copie un texte dans le presse-papiers de Windows.
pub fn set_clipboard_text(text: &str) -> bool {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = (|| -> Option<()> {
            let mem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).ok()?;
            let p = GlobalLock(mem) as *mut u16;
            if p.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
            let _ = GlobalUnlock(mem);
            SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(mem.0))).ok()?;
            Some(())
        })()
        .is_some();
        let _ = CloseClipboard();
        ok
    }
}


/// Windows est-il en thème sombre (applications) ?
pub fn windows_dark() -> bool {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut v: u32 = 1;
    let mut n = 4u32;
    unsafe {
        let r = RegGetValueW(
            HKEY_CURRENT_USER,
            &h("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            &h("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut n),
        );
        r.is_ok() && v == 0
    }
}


/// Dossier Téléchargements de Windows (jamais un dossier OneDrive : le dossier local à la place).
pub fn downloads_dir() -> std::path::PathBuf {
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    let local = env_dir("USERPROFILE", ".").join("Downloads");
    let known = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            std::path::PathBuf::from(s)
        })
    };
    match known {
        Some(k) if !k.as_os_str().is_empty() && !k.to_string_lossy().to_lowercase().contains("onedrive") => k,
        _ => local,
    }
}

/// « 2026-12-09 03-58-12 » (heure locale), pour nommer un fichier.
pub fn local_stamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Copie une image (pixels BGRA, de haut en bas) dans le presse-papiers.
pub fn set_clipboard_image(w: usize, height: usize, bgra: &[u8], png: &[u8]) -> bool {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::CF_DIB;
    if bgra.len() < w * height * 4 {
        return false;
    }
    // image « DIB » 32 bits, lignes de bas en haut (lue par toutes les applications)
    let mut dib = Vec::with_capacity(40 + w * height * 4);
    let push32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    push32(&mut dib, 40);
    push32(&mut dib, w as u32);
    push32(&mut dib, height as u32);
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    push32(&mut dib, 0); // BI_RGB
    push32(&mut dib, (w * height * 4) as u32);
    push32(&mut dib, 2835);
    push32(&mut dib, 2835);
    push32(&mut dib, 0);
    push32(&mut dib, 0);
    for row in (0..height).rev() {
        dib.extend_from_slice(&bgra[row * w * 4..(row + 1) * w * 4]);
    }
    let put = |fmt: u32, bytes: &[u8]| -> bool {
        unsafe {
            let Ok(mem): Result<HGLOBAL, _> = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
            let p = GlobalLock(mem) as *mut u8;
            if p.is_null() {
                return false;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(mem);
            SetClipboardData(fmt, Some(HANDLE(mem.0))).is_ok()
        }
    };
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = put(CF_DIB.0 as u32, &dib);
        // format PNG en plus : garde la transparence et la qualité dans les applications qui le lisent
        let png_fmt = RegisterClipboardFormatW(&h("PNG"));
        if png_fmt != 0 {
            put(png_fmt, png);
        }
        let _ = CloseClipboard();
        ok
    }
}


/// Fenêtre « Ouvrir » de Windows ; `types` : (nom, motifs « *.json;*.txt »).
pub fn pick_file(hwnd: isize, title: &str, types: &[(&str, &str)]) -> Option<std::path::PathBuf> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, SIGDN_FILESYSPATH};
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let names: Vec<windows::core::HSTRING> = types.iter().map(|(n, _)| h(n)).collect();
        let pats: Vec<windows::core::HSTRING> = types.iter().map(|(_, p)| h(p)).collect();
        let specs: Vec<COMDLG_FILTERSPEC> = names.iter().zip(&pats).map(|(n, p)| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(p.as_ptr()) }).collect();
        let _ = dlg.SetFileTypes(&specs);
        let _ = dlg.SetTitle(&h(title));
        if let Ok(o) = dlg.GetOptions() {
            let _ = dlg.SetOptions(o | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM);
        }
        dlg.Show(Some(HWND(hwnd as _))).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(std::path::PathBuf::from)
    }
}

/// Le PC tourne-t-il sur batterie (secteur débranché) ?
pub fn on_battery() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut st = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut st).is_ok() && st.ACLineStatus == 0 }
}

/// Image ramenée à `max_w`×`max_h` au plus et réenregistrée en JPEG (fond de la page Nouvel onglet).
pub fn reencode_jpeg(bytes: &[u8], max_w: u32, max_h: u32) -> Option<Vec<u8>> {
    use windows::core::Interface;
    use windows_future::IAsyncOperation;
    use windows::Graphics::Imaging::*;
    use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
    let input = InMemoryRandomAccessStream::new().ok()?;
    let w = DataWriter::CreateDataWriter(&input).ok()?;
    w.WriteBytes(bytes).ok()?;
    let op: IAsyncOperation<u32> = w.StoreAsync().ok()?.cast().ok()?;
    op.join().ok()?;
    let _ = w.DetachStream();
    input.Seek(0).ok()?;
    let dec = BitmapDecoder::CreateAsync(&input).ok()?.join().ok()?;
    let (sw, sh) = (dec.OrientedPixelWidth().ok()?, dec.OrientedPixelHeight().ok()?);
    if sw == 0 || sh == 0 {
        return None;
    }
    let k = (max_w as f64 / sw as f64).min(max_h as f64 / sh as f64).min(1.0);
    let (tw, th) = (((sw as f64) * k).round().max(1.0) as u32, ((sh as f64) * k).round().max(1.0) as u32);
    let tr = BitmapTransform::new().ok()?;
    tr.SetScaledWidth(tw).ok()?;
    tr.SetScaledHeight(th).ok()?;
    tr.SetInterpolationMode(BitmapInterpolationMode::Fant).ok()?;
    let px = dec
        .GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, &tr, ExifOrientationMode::RespectExifOrientation, ColorManagementMode::DoNotColorManage)
        .ok()?
        .join()
        .ok()?
        .DetachPixelData()
        .ok()?;
    let out = InMemoryRandomAccessStream::new().ok()?;
    let enc = BitmapEncoder::CreateAsync(BitmapEncoder::JpegEncoderId().ok()?, &out).ok()?.join().ok()?;
    enc.SetPixelData(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, tw, th, 96.0, 96.0, &px).ok()?;
    enc.FlushAsync().ok()?.join().ok()?;
    let size = out.Size().ok()? as u32;
    out.Seek(0).ok()?;
    let r = DataReader::CreateDataReader(&out.GetInputStreamAt(0).ok()?).ok()?;
    r.LoadAsync(size).ok()?.join().ok()?;
    let mut buf = vec![0u8; size as usize];
    r.ReadBytes(&mut buf).ok()?;
    Some(buf)
}

// ------------------------------------------------------------------ barre des tâches

/// Raccourcis du clic droit sur RustNgo dans la barre des tâches (et le menu Démarrer).
pub const TASKS: &[(&str, &str, &str)] = &[
    ("nouvel-onglet", "Nouvel onglet", "Ouvrir un nouvel onglet"),
    ("prive", "Nouvel onglet privé", "Navigation privée : rien n'est gardé"),
    ("vols", "Vols pas chers", "Chercher des vols pas chers"),
    ("bibliotheque", "Bibliothèque de scans", "Séries suivies et nouveaux chapitres"),
    ("plus-tard", "À lire plus tard", "Articles gardés, lisibles sans connexion"),
];

/// Pose la liste des raccourcis (« liste de raccourcis » de Windows). Erreur : rien n'est changé.
pub fn set_jump_list(vols: bool, library: bool) -> windows::core::Result<()> {
    use windows::core::Interface;
    use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ShellLink};
    let exe = std::env::current_exe().map_err(|_| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))?;
    let exe = HSTRING::from(exe.as_os_str());
    unsafe {
        let list: ICustomDestinationList = CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        let mut slots = 0u32;
        let _removed: IObjectArray = list.BeginList(&mut slots)?;
        let tasks: IObjectCollection = CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        // une fonction coupée (Paramètres > Fonctions) n'a pas de raccourci
        for (arg, title, tip) in TASKS.iter().filter(|(a, _, _)| (vols || *a != "vols") && (library || *a != "bibliotheque")) {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&exe)?;
            let (title, tip) = (rustngo::i18n::tr(title), rustngo::i18n::tr(tip));
            link.SetArguments(&HSTRING::from(format!("--tache={arg}")))?;
            link.SetIconLocation(&exe, 0)?;
            link.SetDescription(&HSTRING::from(tip.as_str()))?;
            let ps: IPropertyStore = link.cast()?;
            ps.SetValue(&PKEY_Title, &PROPVARIANT::from(title.as_str()))?;
            ps.Commit()?;
            tasks.AddObject(&link)?;
        }
        let arr: IObjectArray = tasks.cast()?;
        list.AddUserTasks(&arr)?;
        list.CommitList()?;
    }
    Ok(())
}

/// État de la barre de progression sur le bouton de RustNgo dans la barre des tâches.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Progress {
    None,
    Indeterminate,
    Normal(u64, u64),
    Paused(u64, u64),
}

thread_local! {
    static TASKBAR: std::cell::RefCell<Option<windows::Win32::UI::Shell::ITaskbarList3>> = const { std::cell::RefCell::new(None) };
}

pub fn taskbar_progress(hwnd: isize, p: Progress) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList, TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED};
    TASKBAR.with(|t| {
        let mut t = t.borrow_mut();
        if t.is_none() {
            let created: windows::core::Result<ITaskbarList3> = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) };
            if let Ok(tb) = created {
                if unsafe { tb.HrInit() }.is_ok() {
                    *t = Some(tb);
                }
            }
        }
        let Some(tb) = t.as_ref() else { return };
        let w = HWND(hwnd as *mut _);
        unsafe {
            let _ = match p {
                Progress::None => tb.SetProgressState(w, TBPF_NOPROGRESS),
                Progress::Indeterminate => tb.SetProgressState(w, TBPF_INDETERMINATE),
                Progress::Normal(done, total) => tb.SetProgressState(w, TBPF_NORMAL).and_then(|_| tb.SetProgressValue(w, done, total.max(1))),
                Progress::Paused(done, total) => tb.SetProgressState(w, TBPF_PAUSED).and_then(|_| tb.SetProgressValue(w, done, total.max(1))),
            };
        }
    });
}

/// Fait clignoter le bouton de RustNgo dans la barre des tâches (jusqu'à ce que la fenêtre revienne au premier plan).
pub fn flash_taskbar(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{FlashWindowEx, FLASHWINFO, FLASHW_TIMERNOFG, FLASHW_TRAY};
    let info = FLASHWINFO { cbSize: std::mem::size_of::<FLASHWINFO>() as u32, hwnd: HWND(hwnd as *mut _), dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 3, dwTimeout: 0 };
    unsafe {
        let _ = FlashWindowEx(&info);
    }
}

/// Langue de l'utilisateur dans Windows (« fr-FR », « zh-CN »…).
pub fn system_lang() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if n > 1 {
        String::from_utf16_lossy(&buf[..(n as usize - 1)])
    } else {
        String::new()
    }
}
