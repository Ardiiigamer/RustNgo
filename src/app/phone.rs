//! Synchronisation avec le téléphone (favoris, historique, lectures de scans, onglets ouverts).
//!
//! Le PC n'écoute sur le réseau que si l'utilisateur l'a activé dans le panneau « Téléphone », et ne
//! répond qu'aux appareils du réseau local. Une association n'est possible que dans les 5 minutes qui
//! suivent un clic sur « Associer un téléphone », et doit être acceptée sur le PC avec un code à
//! comparer. Le protocole lui-même (clés, chiffrement, fusion) est dans `rustngo::sync`.

use super::{debug_log, sys, App, Ev};
use rustngo::store::{save_json, Bookmark, HistoryEntry};
use rustngo::sync::{self, Device, Host, SyncBm, SyncHist, SyncRead, SyncState, SyncTab};
use rustngo::util::now_ms;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, TcpListener, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use tao::event_loop::EventLoopProxy;

/// Fenêtre d'association après un clic sur « Associer un téléphone ».
const PAIR_WINDOW_MS: u64 = 5 * 60 * 1000;

pub enum PhoneEv {
    Ask { ticket: u64, name: String, code: String, answer: mpsc::Sender<bool> },
    Cancelled(u64, String),
    Paired { ticket: u64, dev: String, name: String, key: [u8; 32] },
    Exchange { dev: String, req: Value, reply: mpsc::Sender<Value> },
}

pub struct PcHost {
    proxy: Mutex<EventLoopProxy<Ev>>,
    id: String,
    name: String,
    pair_until: AtomicU64,
    keys: Mutex<HashMap<String, [u8; 32]>>,
}

impl PcHost {
    fn send(&self, ev: PhoneEv) {
        let _ = self.proxy.lock().unwrap().send_event(Ev::Phone(ev));
    }
}

impl Host for PcHost {
    fn me(&self) -> (String, String) {
        (self.id.clone(), self.name.clone())
    }
    fn pairing_open(&self) -> bool {
        now_ms() < self.pair_until.load(Ordering::Relaxed)
    }
    fn ask_pair(&self, ticket: u64, _dev: &str, name: &str, code: &str, answer: mpsc::Sender<bool>) {
        self.send(PhoneEv::Ask { ticket, name: name.into(), code: code.into(), answer });
    }
    fn pair_cancelled(&self, ticket: u64, why: &str) {
        self.send(PhoneEv::Cancelled(ticket, why.into()));
    }
    fn paired(&self, ticket: u64, dev: &str, name: &str, key: [u8; 32]) {
        // utilisable tout de suite (le téléphone synchronise juste après l'association)
        self.keys.lock().unwrap().insert(dev.to_string(), key);
        self.send(PhoneEv::Paired { ticket, dev: dev.into(), name: name.into(), key });
    }
    fn key_for(&self, dev: &str) -> Option<[u8; 32]> {
        self.keys.lock().unwrap().get(dev).copied()
    }
    fn exchange(&self, dev: &str, req: Value) -> Option<Value> {
        let (tx, rx) = mpsc::channel();
        self.send(PhoneEv::Exchange { dev: dev.into(), req, reply: tx });
        rx.recv_timeout(Duration::from_secs(40)).ok()
    }
}

/// Serveur en marche : il s'arrête quand on le lâche.
pub struct Server {
    stop: Arc<AtomicBool>,
    host: Arc<PcHost>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Adresse du réseau local (ou de cette machine) : les autres sont ignorées.
fn local_peer(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return v4.is_private() || v4.is_loopback() || v4.is_link_local();
            }
            let s = v.segments()[0];
            v.is_loopback() || (s & 0xfe00) == 0xfc00 || (s & 0xffc0) == 0xfe80
        }
    }
}

fn start(host: Arc<PcHost>) -> Result<Server, String> {
    let l = TcpListener::bind(("0.0.0.0", sync::PORT)).map_err(|e| format!("le port {} est déjà pris ({e})", sync::PORT))?;
    l.set_nonblocking(true).map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let busy = Arc::new(AtomicUsize::new(0));
    {
        let (stop, host, busy) = (stop.clone(), host.clone(), busy.clone());
        std::thread::Builder::new()
            .name("synchro".into())
            .spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    match l.accept() {
                        Ok((s, peer)) => {
                            // seulement le réseau local, et quelques échanges à la fois
                            if !local_peer(peer.ip()) || busy.load(Ordering::Relaxed) >= 4 {
                                continue;
                            }
                            let _ = s.set_nonblocking(false);
                            let (host, busy) = (host.clone(), busy.clone());
                            busy.fetch_add(1, Ordering::Relaxed);
                            let _ = std::thread::Builder::new().name("synchro-echange".into()).spawn(move || {
                                let _ = sync::serve(s, &*host);
                                busy.fetch_sub(1, Ordering::Relaxed);
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(200)),
                        Err(_) => std::thread::sleep(Duration::from_secs(1)),
                    }
                }
            })
            .map_err(|e| e.to_string())?;
    }
    // le téléphone cherche le PC sur le réseau : on lui répond
    if let Ok(u) = UdpSocket::bind(("0.0.0.0", sync::DISCOVERY_PORT)) {
        let _ = u.set_read_timeout(Some(Duration::from_millis(400)));
        let (stop, host) = (stop.clone(), host.clone());
        let _ = std::thread::Builder::new().name("synchro-decouverte".into()).spawn(move || {
            let mut buf = [0u8; 64];
            while !stop.load(Ordering::Relaxed) {
                if let Ok((n, from)) = u.recv_from(&mut buf) {
                    if local_peer(from.ip()) {
                        if let Some(a) = sync::discovery_answer(&buf[..n], &host.id, &host.name) {
                            let _ = u.send_to(&a, from);
                        }
                    }
                }
            }
        });
    }
    Ok(Server { stop, host })
}

/// Nom de ce PC (celui que Windows ou Linux lui donne).
fn pc_name() -> String {
    let n = std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_default();
    sync::clean_name(n.trim())
}

/// Adresse de ce PC sur le réseau local (aucun paquet n'est envoyé : on demande juste la route).
fn lan_ip() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.168.1.1:9").or_else(|_| s.connect("10.0.0.1:9")).ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then(|| ip.to_string())
}

struct Pending {
    ticket: u64,
    name: String,
    code: String,
    answer: mpsc::Sender<bool>,
}

#[derive(Default)]
pub struct Phone {
    state: SyncState,
    server: Option<Server>,
    pending: Option<Pending>,
    msg: String,
    error: String,
    addr: String,
}

fn state_path(app: &App) -> PathBuf {
    app.paths.config.join("synchro.json")
}

fn tab_list(v: &[SyncTab]) -> Value {
    json!(v.iter().map(|t| json!({"url": t.url, "title": t.title})).collect::<Vec<_>>())
}

impl App {
    /// Au démarrage : identité du PC, et serveur si la synchronisation est activée.
    pub(super) fn phone_init(&mut self) {
        let mut st: SyncState = rustngo::store::load_json(&state_path(self));
        if st.id.len() != 32 {
            st.id = sync::new_device_id();
            let _ = save_json(&state_path(self), &st);
        }
        self.phone.state = st;
        self.phone_apply();
    }

    fn phone_save(&self) {
        let _ = save_json(&state_path(self), &self.phone.state);
    }

    /// Démarre ou arrête le serveur selon le réglage.
    pub(super) fn phone_apply(&mut self) {
        let on = self.settings.sync_enabled && self.settings.feature("sync");
        if !on {
            self.phone.server = None;
            if let Some(p) = self.phone.pending.take() {
                let _ = p.answer.send(false);
            }
            self.phone.error.clear();
            return;
        }
        if self.phone.server.is_some() {
            return;
        }
        let host = Arc::new(PcHost {
            proxy: Mutex::new(self.proxy.clone()),
            id: self.phone.state.id.clone(),
            name: pc_name(),
            pair_until: AtomicU64::new(0),
            keys: Mutex::new(HashMap::new()),
        });
        match start(host) {
            Ok(s) => {
                self.phone.server = Some(s);
                self.phone.error.clear();
                self.phone_keys();
            }
            Err(e) => {
                self.phone.error = format!("La synchronisation n'a pas pu démarrer : {e}.");
                debug_log(&self.paths, &self.phone.error);
            }
        }
        self.phone.addr = lan_ip().unwrap_or_default();
    }

    /// Clés des téléphones associés, pour le serveur.
    fn phone_keys(&self) {
        let Some(s) = &self.phone.server else { return };
        let mut keys = s.host.keys.lock().unwrap();
        keys.clear();
        for d in &self.phone.state.devices {
            let k = sys::unprotect(&d.key).and_then(|h| sync::unhex(&h)).and_then(|b| <[u8; 32]>::try_from(b).ok());
            if let Some(k) = k {
                keys.insert(d.id.clone(), k);
            }
        }
    }

    pub(super) fn on_phone(&mut self, ev: PhoneEv) {
        match ev {
            PhoneEv::Ask { ticket, name, code, answer } => {
                if let Some(old) = self.phone.pending.replace(Pending { ticket, name, code, answer }) {
                    let _ = old.answer.send(false);
                }
                self.phone.msg.clear();
                if self.panel_kind != "sync" {
                    self.toggle_panel("sync");
                }
                self.window.set_minimized(false);
                self.window.set_focus();
            }
            PhoneEv::Cancelled(ticket, why) => {
                if self.phone.pending.as_ref().map(|p| p.ticket) == Some(ticket) {
                    self.phone.pending = None;
                }
                if !why.is_empty() {
                    self.phone.msg = why;
                }
            }
            PhoneEv::Paired { ticket, dev, name, key } => {
                if self.phone.pending.as_ref().map(|p| p.ticket) == Some(ticket) {
                    self.phone.pending = None;
                }
                let Some(protected) = sys::protect(&sync::hex(&key)) else {
                    self.phone.msg = "La clé d'association n'a pas pu être protégée : association annulée.".into();
                    if let Some(s) = &self.phone.server {
                        s.host.keys.lock().unwrap().remove(&dev);
                    }
                    return;
                };
                self.phone.state.devices.retain(|d| d.id != dev);
                self.phone.state.devices.push(Device { id: dev, name: name.clone(), key: protected, added: now_ms(), ..Default::default() });
                self.phone_save();
                if let Some(s) = &self.phone.server {
                    s.host.pair_until.store(0, Ordering::Relaxed);
                }
                self.phone.msg = format!("« {name} » est associé. La première synchronisation se fait tout de suite.");
            }
            PhoneEv::Exchange { dev, req, reply } => {
                let v = self.phone_exchange(&dev, req);
                let _ = reply.send(v);
            }
        }
        self.panel_dirty = true;
        self.ui_dirty = true;
    }

    /// Un échange avec un téléphone associé : fusion des deux côtés, réponse à lui renvoyer.
    fn phone_exchange(&mut self, dev: &str, req: Value) -> Value {
        let now = now_ms();
        let Some(di) = self.phone.state.devices.iter().position(|d| d.id == dev) else {
            return json!({"op": "error", "error": "Ce téléphone n'est plus associé au PC : associe-le à nouveau."});
        };
        if req["op"] != "sync" {
            return json!({"op": "error", "error": "Demande inconnue"});
        }
        // favoris : fusion en trois temps (ajouts et retraits des deux côtés)
        let remote = sync::clean_bookmarks(sync::read_list::<SyncBm>(&req["bookmarks"], 20_000));
        let local: Vec<SyncBm> = self.bookmarks.items.iter().map(|b| SyncBm { url: b.url.clone(), title: b.title.clone(), ts: b.added }).collect();
        let base: HashSet<String> = self.phone.state.devices[di].base.iter().cloned().collect();
        let m = sync::merge_bookmarks(&local, &remote, &base);
        if !m.remove_local.is_empty() || !m.add_local.is_empty() {
            let gone: HashSet<&String> = m.remove_local.iter().collect();
            self.bookmarks.items.retain(|b| !gone.contains(&b.url));
            for b in &m.add_local {
                self.bookmarks.items.push(Bookmark { url: b.url.clone(), title: b.title.clone(), folder: String::new(), added: if b.ts > 0 { b.ts } else { now }, icon: String::new() });
            }
            self.bookmarks.dirty = true;
            self.bookmarks.save(&self.paths.bookmarks());
        }
        // historique : seulement ce qui est nouveau depuis la dernière synchronisation
        let hist_on = self.settings.history_days != 0;
        let mut added_hist = 0;
        if hist_on && req["historyOn"].as_bool().unwrap_or(false) {
            let h: Vec<HistoryEntry> = sync::clean_history(sync::read_list::<SyncHist>(&req["history"], 20_000))
                .into_iter()
                .map(|e| HistoryEntry { url: e.url, title: e.title, ts: e.ts })
                .collect();
            if !h.is_empty() {
                added_hist = self.history.merge(h, self.settings.history_days, now);
                self.history.save(&self.paths.history(), self.settings.history_days);
            }
        }
        let since = self.phone.state.devices[di].last_sync;
        let out_hist: Vec<SyncHist> = if hist_on {
            let from = if since > 0 { since.saturating_sub(60_000) } else { now.saturating_sub(30 * 86_400_000) };
            let mut v: Vec<SyncHist> = self.history.entries.iter().rev().filter(|e| e.ts >= from).take(3000).map(|e| SyncHist { url: e.url.clone(), title: e.title.clone(), ts: e.ts }).collect();
            v.reverse();
            v
        } else {
            Vec::new()
        };
        // lectures de scans : la plus récente gagne ; la bibliothèque suit les chapitres lus sur le téléphone
        let reads = sync::clean_reading(sync::read_list::<SyncRead>(&req["reading"], 300));
        let mut lib_changed = false;
        for r in &reads {
            if r.num > 0.0 {
                let c = rustngo::library::ChapterInfo {
                    series: r.series.clone(),
                    name: r.name.clone(),
                    num: r.num,
                    url: r.url.clone(),
                    series_url: String::new(),
                    cover: String::new(),
                    next: String::new(),
                    prev: String::new(),
                };
                lib_changed |= self.library.on_read(&c);
            }
        }
        if lib_changed {
            let _ = save_json(&self.paths.library(), &self.library);
        }
        if sync::merge_reading(&mut self.reading, &reads) {
            let _ = save_json(&self.paths.reading(), &self.reading);
        }
        let out_read: Vec<SyncRead> = self
            .reading
            .items
            .iter()
            .map(|p| {
                let followed = self.library.items.iter().find(|f| f.series == p.series);
                SyncRead {
                    series: p.series.clone(),
                    name: followed.map(|f| f.name.clone()).unwrap_or_default(),
                    num: rustngo::library::chapter_num_url(&p.url).or_else(|| rustngo::library::chapter_num_text(&p.title)).unwrap_or(0.0),
                    url: p.url.clone(),
                    title: p.title.clone(),
                    frac: p.frac as f64,
                    ts: p.ts,
                }
            })
            .collect();
        // onglets ouverts des deux côtés (jamais les onglets privés)
        let tabs = sync::clean_tabs(sync::read_list::<SyncTab>(&req["tabs"], 200));
        let out_tabs: Vec<SyncTab> =
            self.tabs.iter().filter(|t| !t.private && t.url.starts_with("http")).map(|t| SyncTab { url: t.url.clone(), title: t.title.clone() }).collect();
        let d = &mut self.phone.state.devices[di];
        d.name = sync::clean_name(req["name"].as_str().unwrap_or(&d.name));
        d.base = m.result.iter().map(|b| b.url.clone()).collect();
        d.tabs = tabs;
        d.tabs_ts = now;
        d.last_sync = now;
        let summary = format!(
            "Synchronisé avec « {} » : {} favori{} reçu{}, {} retiré{}, {} page{} d'historique reçue{}.",
            d.name,
            m.add_local.len(),
            if m.add_local.len() > 1 { "s" } else { "" },
            if m.add_local.len() > 1 { "s" } else { "" },
            m.remove_local.len(),
            if m.remove_local.len() > 1 { "s" } else { "" },
            added_hist,
            if added_hist > 1 { "s" } else { "" },
            if added_hist > 1 { "s" } else { "" },
        );
        self.phone.msg = summary;
        self.phone_save();
        self.panel_dirty = true;
        json!({
            "op": "done", "name": pc_name(),
            "bookmarks": m.result, "history": out_hist, "historyOn": hist_on,
            "reading": out_read, "tabs": out_tabs,
        })
    }

    /// Une demande d'association attend une réponse (pastille sur le bouton).
    pub(super) fn phone_asking(&self) -> bool {
        self.phone.pending.is_some()
    }

    pub(super) fn phone_panel(&self) -> Value {
        let p = &self.phone;
        let until = p.server.as_ref().map(|s| s.host.pair_until.load(Ordering::Relaxed)).unwrap_or(0);
        json!({
            "enabled": self.settings.sync_enabled, "running": p.server.is_some(), "error": p.error,
            "name": p.server.as_ref().map(|s| s.host.name.clone()).unwrap_or_else(pc_name), "addr": p.addr,
            "pairUntil": if until > now_ms() { until } else { 0 },
            "pending": p.pending.as_ref().map(|q| json!({"name": q.name, "code": q.code})),
            "msg": p.msg, "history": self.settings.history_days != 0,
            "devices": p.state.devices.iter().map(|d| json!({
                "id": d.id, "name": d.name, "added": d.added, "lastSync": d.last_sync,
                "tabs": tab_list(&d.tabs), "tabsTs": d.tabs_ts,
            })).collect::<Vec<_>>(),
        })
    }

    /// Actions du panneau « Téléphone ».
    pub(super) fn phone_panel_msg(&mut self, t: &str, m: &Value) {
        match t {
            "phonePair" => {
                if let Some(s) = &self.phone.server {
                    s.host.pair_until.store(now_ms() + PAIR_WINDOW_MS, Ordering::Relaxed);
                    self.phone.msg.clear();
                    self.phone.addr = lan_ip().unwrap_or_default();
                }
            }
            "phonePairStop" => {
                if let Some(s) = &self.phone.server {
                    s.host.pair_until.store(0, Ordering::Relaxed);
                }
            }
            "phoneAnswer" => {
                if let Some(p) = self.phone.pending.take() {
                    let ok = m["ok"].as_bool().unwrap_or(m["v"] == "1");
                    let _ = p.answer.send(ok);
                    self.phone.msg = if ok { format!("En attente de la confirmation sur « {} »…", p.name) } else { "Association refusée.".into() };
                }
            }
            "phoneRemove" => {
                let id = m["dev"].as_str().or(m["v"].as_str()).unwrap_or("");
                self.phone.state.devices.retain(|d| d.id != id);
                if let Some(s) = &self.phone.server {
                    s.host.keys.lock().unwrap().remove(id);
                }
                self.phone_save();
                self.phone.msg = "Téléphone dissocié : il ne peut plus se synchroniser avec ce PC.".into();
            }
            _ => return,
        }
        self.panel_dirty = true;
    }
}

#[cfg(test)]
mod essais {
    use super::local_peer;

    #[test]
    fn reseau_local_seulement() {
        for ok in ["192.168.1.20", "10.0.0.3", "172.16.4.1", "127.0.0.1", "169.254.1.1", "fe80::1", "fd00::5", "::ffff:192.168.0.2"] {
            assert!(local_peer(ok.parse().unwrap()), "{ok}");
        }
        for no in ["8.8.8.8", "172.32.0.1", "2a01:e0a::1", "::ffff:1.1.1.1"] {
            assert!(!local_peer(no.parse().unwrap()), "{no}");
        }
    }
}
