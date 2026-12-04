//! Accès Claude : serveur local (canal nommé Windows) + scripts de lecture/action dans les pages.
//!
//! Sécurité :
//! - canal nommé local uniquement (clients réseau rejetés), réservé au compte de l'utilisateur ;
//! - jeton aléatoire régénéré à chaque lancement (fichier dans le profil de l'utilisateur) ;
//! - désactivé par défaut ; onglets privés, champs mot de passe et sites interdits inaccessibles ;
//! - toute action (ouvrir, cliquer, écrire) demande une confirmation dans le navigateur.

use super::Ev;
use rustngo::mcp::PIPE_NAME;
use rustngo::util::ct_eq;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::FromRawHandle;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;
use tao::event_loop::EventLoopProxy;
use windows::Win32::Foundation::{GetLastError, HLOCAL, LocalFree, ERROR_PIPE_CONNECTED};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{FlushFileBuffers, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::*;

pub struct ClaudeReq {
    pub tool: String,
    pub args: Value,
}

pub fn reply_ok(text: impl Into<String>) -> String {
    json!({"ok": true, "text": text.into()}).to_string()
}

pub fn reply_err(text: impl Into<String>) -> String {
    json!({"ok": false, "text": text.into()}).to_string()
}

/// Démarre le serveur (une seule fois). Les requêtes sont traitées une par une.
pub fn start_server(token: String, enabled: Arc<AtomicBool>, proxy: EventLoopProxy<Ev>) {
    std::thread::spawn(move || loop {
        let handle = unsafe {
            // D:P(A;;GA;;;OW)(A;;GA;;;SY) : seuls le propriétaire (ton compte) et le système y ont accès.
            let mut psd = PSECURITY_DESCRIPTOR::default();
            let sddl = windows::core::HSTRING::from("D:P(A;;GA;;;OW)(A;;GA;;;SY)");
            let have_sd = ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut psd, None).is_ok();
            let sa = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: psd.0,
                bInheritHandle: false.into(),
            };
            let h = CreateNamedPipeW(
                &windows::core::HSTRING::from(PIPE_NAME),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64 * 1024,
                64 * 1024,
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
        let mut file = unsafe { File::from_raw_handle(handle.0) };
        if connected {
            let answer = serve_one(&file, &token, &enabled, &proxy);
            let _ = file.write_all(answer.as_bytes());
            let _ = file.write_all(b"\n");
            unsafe {
                let _ = FlushFileBuffers(handle);
                let _ = DisconnectNamedPipe(handle);
            }
        }
        drop(file);
    });
}

fn serve_one(file: &File, token: &str, enabled: &AtomicBool, proxy: &EventLoopProxy<Ev>) -> String {
    let mut line = String::new();
    let mut reader = BufReader::new(file.take(1 << 20));
    if reader.read_line(&mut line).is_err() {
        return reply_err("Requête illisible.");
    }
    let Ok(req) = serde_json::from_str::<Value>(&line) else {
        return reply_err("Requête invalide.");
    };
    if !ct_eq(req["token"].as_str().unwrap_or(""), token) {
        return reply_err("Jeton refusé : relance l'outil RustNgo dans Claude.");
    }
    if !enabled.load(Ordering::SeqCst) {
        return reply_err("L'accès Claude est désactivé dans RustNgo (panneau Claude de la barre d'outils).");
    }
    let (tx, rx) = mpsc::channel();
    let r = ClaudeReq { tool: req["tool"].as_str().unwrap_or("").to_string(), args: req["args"].clone() };
    if proxy.send_event(Ev::Claude(r, tx)).is_err() {
        return reply_err("RustNgo est en train de se fermer.");
    }
    rx.recv_timeout(Duration::from_secs(100)).unwrap_or_else(|_| reply_err("Pas de réponse du navigateur (délai dépassé)."))
}

/// Lit la page : texte visible + éléments interactifs numérotés (jamais les valeurs des champs).
pub const EXTRACT_JS: &str = r#"(() => {
  const MAX = 30000;
  document.querySelectorAll('[data-rustngo-id]').forEach((e) => e.removeAttribute('data-rustngo-id'));
  const els = [];
  let n = 0;
  const sel = 'a[href], button, input, textarea, select, summary, [role="button"], [role="link"], [role="tab"], [role="menuitem"], [contenteditable="true"]';
  for (const e of document.querySelectorAll(sel)) {
    if (els.length >= 250) break;
    const t = (e.getAttribute('type') || '').toLowerCase();
    if (t === 'hidden' || t === 'password') continue;
    const r = e.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) continue;
    const st = getComputedStyle(e);
    if (st.visibility === 'hidden' || st.display === 'none') continue;
    const id = ++n;
    e.setAttribute('data-rustngo-id', String(id));
    const tag = e.tagName.toLowerCase();
    const isField = tag === 'input' || tag === 'textarea' || tag === 'select' || e.isContentEditable;
    let label = isField
      ? (e.getAttribute('aria-label') || e.placeholder || e.title || e.name || (e.labels && e.labels[0] && e.labels[0].innerText) || '')
      : (e.innerText || e.getAttribute('aria-label') || e.title || (tag === 'input' ? e.value : '') || '');
    label = String(label).replace(/\s+/g, ' ').trim().slice(0, 90);
    let kind = tag === 'a' ? 'lien' : (tag === 'button' || e.getAttribute('role') === 'button' || t === 'submit' || t === 'button') ? 'bouton'
      : tag === 'select' ? 'liste' : (t === 'checkbox' ? 'case à cocher' : t === 'radio' ? 'choix' : isField ? 'champ' : tag);
    const o = { i: id, k: kind, l: label };
    if (tag === 'a') o.h = String(e.href).slice(0, 120);
    els.push(o);
  }
  let text = document.body ? document.body.innerText : '';
  text = text.replace(/\n{3,}/g, '\n\n');
  if (text.length > MAX) text = text.slice(0, MAX) + '\n[… texte tronqué]';
  return JSON.stringify({ title: document.title, url: location.href, text, elements: els });
})()"#;

pub fn click_js(n: u64) -> String {
    format!(
        r#"(() => {{ const e = document.querySelector('[data-rustngo-id="{n}"]'); if (!e) return 'Élément introuvable : la page a peut-être changé, refais read_page.';
  if ((e.getAttribute('type') || '').toLowerCase() === 'password') return 'Refusé : champ mot de passe.';
  e.scrollIntoView({{ block: 'center' }}); e.click(); return 'Clic effectué. Refais read_page pour voir le résultat.'; }})()"#
    )
}

pub fn type_js(n: u64, text: &str, submit: bool) -> String {
    let t = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"(() => {{ const e = document.querySelector('[data-rustngo-id="{n}"]'); if (!e) return 'Élément introuvable : refais read_page.';
  if ((e.getAttribute('type') || '').toLowerCase() === 'password') return 'Refusé : champ mot de passe.';
  const T = {t}; e.focus();
  if (e.isContentEditable) {{ document.execCommand('selectAll', false); document.execCommand('insertText', false, T); }}
  else {{ const proto = e instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    const d = Object.getOwnPropertyDescriptor(proto, 'value'); if (d && d.set) d.set.call(e, T); else e.value = T;
    e.dispatchEvent(new Event('input', {{ bubbles: true }})); e.dispatchEvent(new Event('change', {{ bubbles: true }})); }}
  if ({submit}) {{ if (e.form) {{ if (e.form.requestSubmit) e.form.requestSubmit(); else e.form.submit(); }}
    else {{ for (const k of ['keydown', 'keypress', 'keyup']) e.dispatchEvent(new KeyboardEvent(k, {{ key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true }})); }} }}
  return 'Texte saisi' + ({submit} ? ' et formulaire envoyé.' : '.'); }})()"#
    )
}

/// Met en forme le résultat de EXTRACT_JS pour Claude.
pub fn format_page(raw_json: &str, tab_id: u32) -> Option<(String, Vec<(u64, String)>)> {
    let inner: String = serde_json::from_str(raw_json).ok()?;
    let v: Value = serde_json::from_str(&inner).ok()?;
    let mut out = format!(
        "Titre : {}\nAdresse : {}\nOnglet : {}\n\n--- Texte de la page ---\n{}\n\n--- Éléments interactifs ---\n",
        v["title"].as_str().unwrap_or(""),
        v["url"].as_str().unwrap_or(""),
        tab_id,
        v["text"].as_str().unwrap_or("")
    );
    let mut labels = vec![];
    for e in v["elements"].as_array().into_iter().flatten() {
        let i = e["i"].as_u64().unwrap_or(0);
        let k = e["k"].as_str().unwrap_or("");
        let l = e["l"].as_str().unwrap_or("");
        out.push_str(&format!("[{i}] {k} « {l} »"));
        if let Some(h) = e["h"].as_str() {
            out.push_str(&format!(" → {h}"));
        }
        out.push('\n');
        labels.push((i, format!("{k} « {l} »")));
    }
    Some((out, labels))
}
