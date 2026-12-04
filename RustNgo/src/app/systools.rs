//! Outils système : programmes au démarrage, alimentation, effets visuels, mémoire, élévation.
//! Tout est réversible : on désactive (comme le Gestionnaire des tâches), on ne supprime pas.

use super::sys::h;
use serde::Serialize;
use std::path::PathBuf;
use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HWND, LPARAM, WPARAM};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// ------------------------------------------------------------------ Registre

pub(super) fn open_key(root: HKEY, path: &str, access: REG_SAM_FLAGS) -> Option<HKEY> {
    let mut k = HKEY::default();
    let r = unsafe { RegOpenKeyExW(root, &h(path), None, access | KEY_WOW64_64KEY, &mut k) };
    (r == ERROR_SUCCESS).then_some(k)
}

pub(super) fn create_key(root: HKEY, path: &str) -> Option<HKEY> {
    let mut k = HKEY::default();
    let r = unsafe {
        RegCreateKeyExW(root, &h(path), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_READ | KEY_WRITE | KEY_WOW64_64KEY, None, &mut k, None)
    };
    (r == ERROR_SUCCESS).then_some(k)
}

pub(super) fn close(k: HKEY) {
    unsafe {
        let _ = RegCloseKey(k);
    }
}

/// Valeurs d'une clé : (nom, type, données brutes).
fn values(k: HKEY) -> Vec<(String, u32, Vec<u8>)> {
    let mut out = vec![];
    for i in 0.. {
        let mut name = vec![0u16; 1024];
        let mut nlen = name.len() as u32;
        let mut ty = 0u32;
        let mut data = vec![0u8; 8192];
        let mut dlen = data.len() as u32;
        let r = unsafe {
            RegEnumValueW(k, i, Some(PWSTR(name.as_mut_ptr())), &mut nlen, None, Some(&mut ty), Some(data.as_mut_ptr()), Some(&mut dlen))
        };
        if r != ERROR_SUCCESS {
            break;
        }
        data.truncate(dlen as usize);
        out.push((String::from_utf16_lossy(&name[..nlen as usize]), ty, data));
    }
    out
}

fn reg_string(data: &[u8]) -> String {
    let u: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&u).trim_end_matches('\0').to_string()
}

pub fn read_dword(root: HKEY, path: &str, name: &str) -> Option<u32> {
    let k = open_key(root, path, KEY_READ)?;
    let mut data = [0u8; 4];
    let mut len = 4u32;
    let mut ty = REG_VALUE_TYPE::default();
    let r = unsafe { RegQueryValueExW(k, &h(name), None, Some(&mut ty), Some(data.as_mut_ptr()), Some(&mut len)) };
    close(k);
    (r == ERROR_SUCCESS && ty == REG_DWORD).then(|| u32::from_le_bytes(data))
}

/// Valeur texte (REG_SZ) ; nom vide = valeur par défaut de la clé.
pub fn read_string(root: HKEY, path: &str, name: &str) -> Option<String> {
    let k = open_key(root, path, KEY_READ)?;
    let mut buf = vec![0u8; 2048];
    let mut len = buf.len() as u32;
    let mut ty = REG_VALUE_TYPE::default();
    let r = unsafe { RegQueryValueExW(k, &h(name), None, Some(&mut ty), Some(buf.as_mut_ptr()), Some(&mut len)) };
    close(k);
    if r != ERROR_SUCCESS || (ty != REG_SZ && ty != REG_EXPAND_SZ) {
        return None;
    }
    let words: Vec<u16> = buf[..len as usize].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    Some(String::from_utf16_lossy(&words).trim_end_matches('\0').to_string())
}

pub fn write_string(root: HKEY, path: &str, name: &str, value: &str) -> bool {
    let Some(k) = create_key(root, path) else { return false };
    let mut data: Vec<u8> = value.encode_utf16().flat_map(|w| w.to_le_bytes()).collect();
    data.extend_from_slice(&[0, 0]);
    let r = unsafe { RegSetValueExW(k, &h(name), None, REG_SZ, Some(&data)) };
    close(k);
    r == ERROR_SUCCESS
}

pub fn write_dword(root: HKEY, path: &str, name: &str, value: u32) -> bool {
    let Some(k) = create_key(root, path) else { return false };
    let r = unsafe { RegSetValueExW(k, &h(name), None, REG_DWORD, Some(&value.to_le_bytes())) };
    close(k);
    r == ERROR_SUCCESS
}

// ------------------------------------------------------------------ Programmes au démarrage

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

struct Source {
    id: &'static str,
    label: &'static str,
    admin: bool,
    root: HKEY,
    approved: &'static str,
}

fn sources() -> Vec<Source> {
    vec![
        Source { id: "hkcu_run", label: "Ton compte", admin: false, root: HKEY_CURRENT_USER, approved: "Run" },
        Source { id: "user_folder", label: "Dossier Démarrage (ton compte)", admin: false, root: HKEY_CURRENT_USER, approved: "StartupFolder" },
        Source { id: "hklm_run", label: "Tous les utilisateurs", admin: true, root: HKEY_LOCAL_MACHINE, approved: "Run" },
        Source { id: "hklm_run32", label: "Tous les utilisateurs (32 bits)", admin: true, root: HKEY_LOCAL_MACHINE, approved: "Run32" },
        Source { id: "common_folder", label: "Dossier Démarrage (tous)", admin: true, root: HKEY_LOCAL_MACHINE, approved: "StartupFolder" },
    ]
}

fn startup_folder(id: &str) -> Option<PathBuf> {
    match id {
        "user_folder" => std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\Startup")),
        "common_folder" => std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\StartUp")),
        _ => None,
    }
}

#[derive(Serialize)]
pub struct StartupItem {
    pub source: String,
    pub source_label: String,
    pub name: String,
    pub command: String,
    pub enabled: bool,
    pub admin: bool,
}

fn approved_states(root: HKEY, sub: &str) -> Vec<(String, bool)> {
    let Some(k) = open_key(root, &format!(r"{APPROVED}\{sub}"), KEY_READ) else { return vec![] };
    let v = values(k)
        .into_iter()
        .filter(|(_, ty, d)| *ty == REG_BINARY.0 && !d.is_empty())
        .map(|(n, _, d)| (n, d[0] & 1 == 0))
        .collect();
    close(k);
    v
}

pub fn startup_items() -> Vec<StartupItem> {
    let mut out = vec![];
    for s in sources() {
        let approved = approved_states(s.root, s.approved);
        let enabled_of = |name: &str| approved.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, e)| *e).unwrap_or(true);
        let mut entries: Vec<(String, String)> = vec![];
        if let Some(dir) = startup_folder(s.id) {
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().to_string();
                    if !n.eq_ignore_ascii_case("desktop.ini") {
                        entries.push((n, e.path().to_string_lossy().to_string()));
                    }
                }
            }
        } else {
            let path = if s.id == "hklm_run32" { RUN32 } else { RUN };
            if let Some(k) = open_key(s.root, path, KEY_READ) {
                for (n, ty, d) in values(k) {
                    if ty == REG_SZ.0 || ty == REG_EXPAND_SZ.0 {
                        entries.push((n, reg_string(&d)));
                    }
                }
                close(k);
            }
        }
        for (name, command) in entries {
            out.push(StartupItem {
                source: s.id.into(),
                source_label: s.label.into(),
                enabled: enabled_of(&name),
                name,
                command,
                admin: s.admin,
            });
        }
    }
    out.sort_by_key(|i| i.name.to_lowercase());
    out
}

pub fn startup_needs_admin(source: &str) -> bool {
    sources().iter().find(|s| s.id == source).map(|s| s.admin).unwrap_or(true)
}

/// Active / désactive un programme au démarrage (même méthode que le Gestionnaire des tâches).
pub fn set_startup(source: &str, name: &str, enable: bool) -> bool {
    let Some(s) = sources().into_iter().find(|s| s.id == source) else { return false };
    let Some(k) = create_key(s.root, &format!(r"{APPROVED}\{}", s.approved)) else { return false };
    let mut data = [0u8; 12];
    data[0] = if enable { 2 } else { 3 };
    if !enable {
        let ft = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
        data[4..8].copy_from_slice(&ft.dwLowDateTime.to_le_bytes());
        data[8..12].copy_from_slice(&ft.dwHighDateTime.to_le_bytes());
    }
    let r = unsafe { RegSetValueExW(k, &h(name), None, REG_BINARY, Some(&data)) };
    close(k);
    r == ERROR_SUCCESS
}

// ------------------------------------------------------------------ Alimentation

fn guid_str(g: &GUID) -> String {
    format!("{g:?}")
}

pub fn power_plans() -> (Vec<(String, String)>, String) {
    use windows::Win32::System::Power::*;
    let mut plans = vec![];
    for i in 0.. {
        let mut g = GUID::zeroed();
        let mut size = std::mem::size_of::<GUID>() as u32;
        let r = unsafe { PowerEnumerate(None, None, None, ACCESS_SCHEME, i, Some(&mut g as *mut GUID as *mut u8), &mut size) };
        if r != ERROR_SUCCESS {
            break;
        }
        let mut buf = vec![0u8; 512];
        let mut blen = buf.len() as u32;
        let name = if unsafe { PowerReadFriendlyName(None, Some(&g), None, None, Some(buf.as_mut_ptr()), &mut blen) } == ERROR_SUCCESS {
            reg_string(&buf[..blen as usize])
        } else {
            guid_str(&g)
        };
        plans.push((guid_str(&g), name));
    }
    let mut active = String::new();
    unsafe {
        let mut p: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut p) == ERROR_SUCCESS && !p.is_null() {
            active = guid_str(&*p);
            let _ = windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(p as _)));
        }
    }
    (plans, active)
}

pub fn set_power_plan(guid: &str) -> bool {
    use windows::Win32::System::Power::*;
    let (plans, _) = power_plans();
    if !plans.iter().any(|(g, _)| g == guid) {
        return false;
    }
    let Ok(g) = GUID::try_from(guid) else { return false };
    unsafe { PowerSetActiveScheme(None, Some(&g)) == ERROR_SUCCESS }
}

// ------------------------------------------------------------------ Effets visuels et Mode Jeu

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const GAMEBAR: &str = r"Software\Microsoft\GameBar";

fn spi_get_bool(action: SYSTEM_PARAMETERS_INFO_ACTION) -> bool {
    let mut v = windows::core::BOOL::default();
    unsafe {
        let _ = SystemParametersInfoW(action, 0, Some(&mut v as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    v.as_bool()
}

fn spi_set_bool(action: SYSTEM_PARAMETERS_INFO_ACTION, value: bool) {
    unsafe {
        let _ = SystemParametersInfoW(action, 0, Some(value as usize as *mut _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE);
    }
}

/// Vrai si les animations / la transparence sont réduites.
pub fn lean_visuals() -> bool {
    let anim = spi_get_bool(SPI_GETCLIENTAREAANIMATION);
    let transp = read_dword(HKEY_CURRENT_USER, PERSONALIZE, "EnableTransparency").unwrap_or(1) != 0;
    !anim && !transp
}

pub fn set_lean_visuals(lean: bool) {
    let on = !lean;
    spi_set_bool(SPI_SETCLIENTAREAANIMATION, on);
    spi_set_bool(SPI_SETMENUANIMATION, on);
    spi_set_bool(SPI_SETTOOLTIPANIMATION, on);
    spi_set_bool(SPI_SETCOMBOBOXANIMATION, on);
    spi_set_bool(SPI_SETLISTBOXSMOOTHSCROLLING, on);
    let mut ai = ANIMATIONINFO { cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32, iMinAnimate: on as i32 };
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETANIMATION, ai.cbSize, Some(&mut ai as *mut _ as *mut _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE);
    }
    write_dword(HKEY_CURRENT_USER, PERSONALIZE, "EnableTransparency", on as u32);
    let topic: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();
    unsafe {
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(topic.as_ptr() as isize), SMTO_ABORTIFHUNG, 500, None);
    }
}

pub fn game_mode() -> bool {
    read_dword(HKEY_CURRENT_USER, GAMEBAR, "AutoGameModeEnabled").unwrap_or(1) != 0
}

pub fn set_game_mode(on: bool) -> bool {
    write_dword(HKEY_CURRENT_USER, GAMEBAR, "AutoGameModeEnabled", on as u32)
}

// ------------------------------------------------------------------ Mémoire, disque, processus

pub fn memory() -> (u64, u64, u32) {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe {
        let _ = GlobalMemoryStatusEx(&mut m);
    }
    (m.ullTotalPhys, m.ullAvailPhys, m.dwMemoryLoad)
}

pub fn disk(root: &str) -> (u64, u64) {
    let (mut free, mut total) = (0u64, 0u64);
    unsafe {
        let _ = windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(&h(root), Some(&mut free), Some(&mut total), None);
    }
    (free, total)
}

/// Programmes qui utilisent le plus de mémoire (regroupés par nom).
pub fn top_processes(n: usize) -> Vec<(String, u64, u32)> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut map: std::collections::HashMap<String, (u64, u32)> = Default::default();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return vec![] };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..len]);
            if let Ok(hp) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                let mut pmc = PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
                if GetProcessMemoryInfo(hp, &mut pmc, pmc.cb).is_ok() {
                    let entry = map.entry(name).or_insert((0, 0));
                    entry.0 += pmc.WorkingSetSize as u64;
                    entry.1 += 1;
                }
                let _ = CloseHandle(hp);
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    let mut v: Vec<(String, u64, u32)> = map.into_iter().map(|(k, (b, c))| (k, b, c)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(n);
    v
}

// ------------------------------------------------------------------ Corbeille

pub fn recycle_bin() -> (u64, i64) {
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = SHQueryRecycleBinW(PCWSTR::null(), &mut info);
    }
    (info.i64Size.max(0) as u64, info.i64NumItems)
}

pub fn empty_recycle_bin() -> bool {
    use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
    unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND).is_ok() }
}

// ------------------------------------------------------------------ Élévation (UAC)

/// Lance un programme en administrateur (fenêtre UAC) et attend la fin. Renvoie le code de sortie.
pub fn run_elevated(exe: &str, params: &str) -> Result<u32, String> {
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    let verb = h("runas");
    let file = h(exe);
    let par = h(params);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: HWND::default(),
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(par.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            return Err(if e.code() == windows::Win32::Foundation::ERROR_CANCELLED.to_hresult() {
                "Autorisation administrateur refusée.".into()
            } else {
                format!("Impossible d'obtenir les droits administrateur ({e}).")
            });
        }
        if info.hProcess.is_invalid() {
            return Ok(0);
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 0u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        Ok(code)
    }
}

pub fn self_exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| "RustNgo.exe".into())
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

/// Point de restauration système (PowerShell en administrateur).
pub fn create_restore_point() -> Result<(), String> {
    let cmd = "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command \"try { Checkpoint-Computer -Description 'RustNgo' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop; exit 0 } catch { exit 1 }\"";
    match run_elevated("powershell.exe", cmd)? {
        0 => Ok(()),
        _ => Err("Windows n'a pas créé le point de restauration. La « Protection du système » est peut-être désactivée, ou un point a déjà été créé ces dernières 24 h.".into()),
    }
}

pub fn open_uri(uri: &str) {
    super::sys::open_path(uri);
}
