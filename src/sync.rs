//! Synchronisation entre RustNgo sur le PC et RustNgo sur le téléphone, par le réseau local (le Wi-Fi de la maison).
//!
//! Rien ne passe par Internet ni par un serveur : le PC écoute sur le réseau local (seulement si
//! l'utilisateur l'a activé) et le téléphone vient lui parler.
//!
//! Association : échange de clés X25519. Le téléphone envoie d'abord l'empreinte de sa clé et ne la
//! montre qu'après avoir reçu celle du PC : quelqu'un qui se glisserait entre les deux ne peut donc pas
//! choisir ses clés pour que les codes affichés coïncident. Les deux appareils affichent un code à
//! 6 chiffres ; s'il est le même des deux côtés et que les deux acceptent, l'association est faite.
//! Ensuite, chaque échange est chiffré et authentifié (ChaCha20-Poly1305) avec des clés de session
//! tirées de la clé d'association et de deux nombres aléatoires (un rejeu ne sert à rien).

use crate::store::{ReadPos, Reading};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use x25519_dalek::{PublicKey, StaticSecret};

/// Port TCP des échanges, et port UDP pour trouver le PC sur le réseau.
pub const PORT: u16 = 47821;
pub const DISCOVERY_PORT: u16 = 47822;
pub const DISCOVERY_ASK: &[u8] = b"RUSTNGO-SYNC?1";
pub const VERSION: u64 = 1;
/// Taille maximale d'un message chiffré (favoris + historique + lectures).
pub const MAX_FRAME: usize = 24 << 20;
/// Messages en clair (avant le chiffrement) : courts.
const MAX_PLAIN: usize = 16 * 1024;
/// Temps laissé à l'utilisateur pour comparer les codes et accepter.
pub const PAIR_WAIT: Duration = Duration::from_secs(180);

// ---------------------------------------------------------------- outils

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).expect("générateur aléatoire du système indisponible");
    b
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn unhex_n<const N: usize>(v: &Value) -> Option<[u8; N]> {
    unhex(v.as_str()?)?.try_into().ok()
}

/// Identifiant d'appareil (aléatoire, sans lien avec le matériel).
pub fn new_device_id() -> String {
    hex(&random_bytes::<16>())
}

fn valid_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

/// Nom d'appareil affiché : 40 caractères au plus, sans caractères de contrôle.
pub fn clean_name(s: &str) -> String {
    let n: String = s.chars().filter(|c| !c.is_control()).take(40).collect();
    let n = n.trim().to_string();
    if n.is_empty() {
        "Appareil sans nom".into()
    } else {
        n
    }
}

/// SHA-256 de plusieurs morceaux (chacun précédé de sa longueur : pas d'ambiguïté possible).
fn h(parts: &[&[u8]]) -> [u8; 32] {
    let mut d = Sha256::new();
    for p in parts {
        d.update((p.len() as u32).to_le_bytes());
        d.update(p);
    }
    let out = d.finalize();
    let mut a = [0u8; 32];
    a.copy_from_slice(&out);
    a
}

// ---------------------------------------------------------------- messages

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

pub fn write_frame(w: &mut impl Write, data: &[u8]) -> io::Result<()> {
    if data.len() > MAX_FRAME {
        return Err(bad("message trop grand"));
    }
    w.write_all(&(data.len() as u32).to_be_bytes())?;
    w.write_all(data)?;
    w.flush()
}

pub fn read_frame(r: &mut impl Read, max: usize) -> io::Result<Vec<u8>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > max {
        return Err(bad("message trop grand"));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

fn write_json(w: &mut impl Write, v: &Value) -> io::Result<()> {
    write_frame(w, v.to_string().as_bytes())
}

fn read_json(r: &mut impl Read) -> io::Result<Value> {
    let b = read_frame(r, MAX_PLAIN)?;
    serde_json::from_slice(&b).map_err(|_| bad("message illisible"))
}

fn nonce(ctr: u64) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&ctr.to_le_bytes());
    n
}

/// Chiffrement des messages envoyés (compteur : chaque message a un nonce différent).
pub struct Sealer {
    aead: ChaCha20Poly1305,
    ctr: u64,
}

/// Déchiffrement des messages reçus (dans l'ordre : un message rejoué ou réordonné est refusé).
pub struct Opener {
    aead: ChaCha20Poly1305,
    ctr: u64,
}

impl Sealer {
    pub fn seal(&mut self, plain: &[u8]) -> Vec<u8> {
        let n = nonce(self.ctr);
        self.ctr += 1;
        self.aead.encrypt(Nonce::from_slice(&n), plain).expect("chiffrement")
    }

    pub fn send(&mut self, w: &mut impl Write, v: &Value) -> io::Result<()> {
        let c = self.seal(v.to_string().as_bytes());
        write_frame(w, &c)
    }
}

impl Opener {
    pub fn open(&mut self, c: &[u8]) -> Option<Vec<u8>> {
        let n = nonce(self.ctr);
        let p = self.aead.decrypt(Nonce::from_slice(&n), c).ok()?;
        self.ctr += 1;
        Some(p)
    }

    pub fn recv(&mut self, r: &mut impl Read) -> io::Result<Value> {
        let c = read_frame(r, MAX_FRAME + 16)?;
        let p = self.open(&c).ok_or_else(|| bad("message non authentifié"))?;
        serde_json::from_slice(&p).map_err(|_| bad("message illisible"))
    }
}

/// Clés de session : une par sens, tirées de la clé partagée et des nombres des deux côtés.
pub fn session(key: &[u8; 32], nc: &[u8], ns: &[u8], client: bool) -> (Sealer, Opener) {
    let c2s = h(&[b"rustngo-sync c2s", key, nc, ns]);
    let s2c = h(&[b"rustngo-sync s2c", key, nc, ns]);
    let mk = |k: [u8; 32]| ChaCha20Poly1305::new(Key::from_slice(&k));
    let (tx, rx) = if client { (c2s, s2c) } else { (s2c, c2s) };
    (Sealer { aead: mk(tx), ctr: 0 }, Opener { aead: mk(rx), ctr: 0 })
}

// ---------------------------------------------------------------- association

/// Résultat de l'échange de clés : clé partagée à garder et code à comparer.
#[derive(Clone, Debug, PartialEq)]
pub struct Paired {
    pub key: [u8; 32],
    pub code: String,
}

fn derive(shared: &x25519_dalek::SharedSecret, cpub: &[u8; 32], spub: &[u8; 32]) -> Option<Paired> {
    // clé « faible » (point d'ordre faible) : refusée
    if !shared.was_contributory() {
        return None;
    }
    let s = shared.as_bytes();
    let key = h(&[b"rustngo-pair-key", s, cpub, spub]);
    let c = h(&[b"rustngo-pair-code", s, cpub, spub]);
    let n = u32::from_le_bytes([c[0], c[1], c[2], c[3]]) % 1_000_000;
    Some(Paired { key, code: format!("{:03} {:03}", n / 1000, n % 1000) })
}

/// Côté téléphone.
pub struct PairClient {
    secret: StaticSecret,
    pub public: [u8; 32],
}

impl PairClient {
    pub fn new() -> Self {
        let secret = StaticSecret::from(random_bytes::<32>());
        let public = PublicKey::from(&secret).to_bytes();
        Self { secret, public }
    }

    /// Empreinte envoyée avant la clé elle-même.
    pub fn commit(&self) -> String {
        hex(&h(&[b"rustngo-commit", &self.public]))
    }

    pub fn finish(&self, spub: &[u8; 32]) -> Option<Paired> {
        let shared = self.secret.diffie_hellman(&PublicKey::from(*spub));
        derive(&shared, &self.public, spub)
    }
}

impl Default for PairClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Côté PC.
pub struct PairServer {
    secret: StaticSecret,
    pub public: [u8; 32],
}

impl PairServer {
    pub fn new() -> Self {
        let secret = StaticSecret::from(random_bytes::<32>());
        let public = PublicKey::from(&secret).to_bytes();
        Self { secret, public }
    }

    /// La clé révélée doit correspondre à l'empreinte reçue au début.
    pub fn finish(&self, cpub: &[u8; 32], commit: &str) -> Option<Paired> {
        if hex(&h(&[b"rustngo-commit", cpub])) != commit {
            return None;
        }
        let shared = self.secret.diffie_hellman(&PublicKey::from(*cpub));
        derive(&shared, cpub, &self.public)
    }
}

impl Default for PairServer {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------- données échangées

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct SyncBm {
    pub url: String,
    pub title: String,
    pub ts: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct SyncHist {
    pub url: String,
    pub title: String,
    pub ts: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct SyncRead {
    pub series: String,
    pub name: String,
    pub num: f64,
    pub url: String,
    pub title: String,
    pub frac: f64,
    pub ts: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct SyncTab {
    pub url: String,
    pub title: String,
}

fn web_url(u: &str) -> bool {
    (u.starts_with("https://") || u.starts_with("http://")) && u.len() <= 4000
}

fn cut(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect()
}

/// Liste reçue de l'autre appareil : adresses web seulement, tailles bornées.
pub fn read_list<T: serde::de::DeserializeOwned>(v: &Value, max: usize) -> Vec<T> {
    v.as_array()
        .map(|a| a.iter().take(max).filter_map(|x| serde_json::from_value(x.clone()).ok()).collect())
        .unwrap_or_default()
}

pub fn clean_bookmarks(v: Vec<SyncBm>) -> Vec<SyncBm> {
    let mut seen = HashSet::new();
    v.into_iter()
        .filter(|b| web_url(&b.url) && seen.insert(b.url.clone()))
        .map(|b| SyncBm { title: cut(&b.title, 300), ..b })
        .collect()
}

pub fn clean_history(v: Vec<SyncHist>) -> Vec<SyncHist> {
    v.into_iter().filter(|e| web_url(&e.url) && e.ts > 0).map(|e| SyncHist { title: cut(&e.title, 300), ..e }).collect()
}

pub fn clean_tabs(v: Vec<SyncTab>) -> Vec<SyncTab> {
    v.into_iter().filter(|t| web_url(&t.url)).take(200).map(|t| SyncTab { title: cut(&t.title, 200), ..t }).collect()
}

pub fn clean_reading(v: Vec<SyncRead>) -> Vec<SyncRead> {
    v.into_iter()
        .filter(|r| !r.series.is_empty() && web_url(&r.url) && r.frac.is_finite() && r.num.is_finite())
        .take(300)
        .map(|r| SyncRead {
            series: cut(&r.series, 200),
            name: cut(&r.name, 120),
            title: cut(&r.title, 160),
            frac: r.frac.clamp(0.0, 1.0),
            num: r.num.clamp(0.0, 1e6),
            ..r
        })
        .collect()
}

/// Fusion des favoris en trois temps : `base` = adresses communes après la dernière synchronisation
/// avec cet appareil. Un favori présent dans `base` qui a disparu d'un côté a été retiré : il est
/// retiré de l'autre côté aussi. Un favori absent de `base` est nouveau : il est ajouté de l'autre côté.
#[derive(Debug, Default, PartialEq)]
pub struct BmMerge {
    /// à retirer des favoris locaux (retirés sur l'autre appareil)
    pub remove_local: Vec<String>,
    /// à ajouter aux favoris locaux (ajoutés sur l'autre appareil)
    pub add_local: Vec<SyncBm>,
    /// liste commune après fusion (envoyée à l'autre appareil, et nouvelle base)
    pub result: Vec<SyncBm>,
}

pub fn merge_bookmarks(local: &[SyncBm], remote: &[SyncBm], base: &HashSet<String>) -> BmMerge {
    let lset: HashSet<&str> = local.iter().map(|b| b.url.as_str()).collect();
    let rset: HashSet<&str> = remote.iter().map(|b| b.url.as_str()).collect();
    let mut m = BmMerge::default();
    let mut seen = HashSet::new();
    for b in local {
        if base.contains(&b.url) && !rset.contains(b.url.as_str()) {
            m.remove_local.push(b.url.clone());
        } else if seen.insert(b.url.clone()) {
            m.result.push(b.clone());
        }
    }
    for b in remote {
        if !lset.contains(b.url.as_str()) && !base.contains(&b.url) && seen.insert(b.url.clone()) {
            m.add_local.push(b.clone());
            m.result.push(b.clone());
        }
    }
    m
}

/// Positions de lecture : pour chaque série, la plus récente des deux gagne. Vrai si quelque chose a changé.
pub fn merge_reading(r: &mut Reading, remote: &[SyncRead]) -> bool {
    let mut changed = false;
    for x in remote {
        match r.items.iter().position(|p| p.series == x.series) {
            Some(i) if r.items[i].ts >= x.ts => continue,
            Some(i) => {
                r.items.remove(i);
            }
            None => {}
        }
        let title = if x.title.is_empty() { x.name.clone() } else { x.title.clone() };
        r.items.push(ReadPos { series: x.series.clone(), title, url: x.url.clone(), frac: x.frac as f32, ts: x.ts });
        changed = true;
    }
    if changed {
        r.items.sort_by(|a, b| b.ts.cmp(&a.ts));
        r.items.truncate(150);
    }
    changed
}

// ---------------------------------------------------------------- état gardé sur le PC

/// Téléphone associé.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// clé d'association, protégée (DPAPI sous Windows)
    pub key: String,
    pub added: u64,
    pub last_sync: u64,
    /// favoris communs après la dernière synchronisation
    pub base: Vec<String>,
    /// onglets ouverts sur le téléphone lors de la dernière synchronisation
    pub tabs: Vec<SyncTab>,
    pub tabs_ts: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct SyncState {
    /// identifiant de ce PC
    pub id: String,
    pub devices: Vec<Device>,
}

// ---------------------------------------------------------------- serveur (PC)

/// Ce que le serveur demande à l'application (le PC).
pub trait Host: Send + Sync {
    /// identifiant et nom de ce PC
    fn me(&self) -> (String, String);
    /// l'utilisateur a cliqué sur « Associer un téléphone » il y a moins de 5 minutes
    fn pairing_open(&self) -> bool;
    /// montrer la demande et le code ; la réponse de l'utilisateur arrive par `answer`
    fn ask_pair(&self, ticket: u64, dev: &str, name: &str, code: &str, answer: mpsc::Sender<bool>);
    fn pair_cancelled(&self, ticket: u64, why: &str);
    fn paired(&self, ticket: u64, dev: &str, name: &str, key: [u8; 32]);
    fn key_for(&self, dev: &str) -> Option<[u8; 32]>;
    /// échange de données (favoris, historique…) : la réponse à renvoyer au téléphone
    fn exchange(&self, dev: &str, req: Value) -> Option<Value>;
}

/// Traite une connexion venue du réseau local.
pub fn serve(stream: TcpStream, host: &dyn Host) -> Result<(), String> {
    let e = |x: io::Error| x.to_string();
    stream.set_read_timeout(Some(Duration::from_secs(20))).map_err(e)?;
    stream.set_write_timeout(Some(Duration::from_secs(30))).map_err(e)?;
    let _ = stream.set_nodelay(true);
    let mut r = stream.try_clone().map_err(e)?;
    let mut w = stream;
    let first = read_json(&mut r).map_err(e)?;
    if first["v"].as_u64() != Some(VERSION) {
        let _ = write_json(&mut w, &json!({"op": "error", "error": "Versions de RustNgo différentes : mets à jour le PC et le téléphone."}));
        return Err("version".into());
    }
    match first["op"].as_str() {
        Some("pair") => serve_pair(first, r, w, host),
        Some("hello") => serve_sync(first, r, w, host),
        _ => Err("demande inconnue".into()),
    }
}

fn serve_pair(first: Value, mut r: TcpStream, mut w: TcpStream, host: &dyn Host) -> Result<(), String> {
    let e = |x: io::Error| x.to_string();
    if !host.pairing_open() {
        let _ = write_json(&mut w, &json!({"op": "closed"}));
        return Err("association non ouverte".into());
    }
    let dev = first["dev"].as_str().unwrap_or("").to_string();
    let commit = first["commit"].as_str().unwrap_or("").to_string();
    if !valid_id(&dev) || commit.len() != 64 {
        return Err("demande mal formée".into());
    }
    let name = clean_name(first["name"].as_str().unwrap_or(""));
    let ps = PairServer::new();
    let (my_id, my_name) = host.me();
    write_json(&mut w, &json!({"op": "pair", "pub": hex(&ps.public), "id": my_id, "name": my_name})).map_err(e)?;
    let rev = read_json(&mut r).map_err(e)?;
    let cpub: [u8; 32] = unhex_n(&rev["pub"]).ok_or("clé mal formée")?;
    let p = ps.finish(&cpub, &commit).ok_or("la clé ne correspond pas à l'empreinte")?;
    let (mut seal, mut open) = session(&p.key, &cpub, &ps.public, false);
    r.set_read_timeout(Some(PAIR_WAIT + Duration::from_secs(20))).map_err(e)?;
    // réponse du téléphone, lue pendant que l'utilisateur regarde le PC
    let (ptx, prx) = mpsc::channel::<bool>();
    std::thread::spawn(move || {
        let ok = open.recv(&mut r).map(|v| v["op"] == "ok").unwrap_or(false);
        let _ = ptx.send(ok);
    });
    let ticket = u64::from_le_bytes(random_bytes::<8>());
    let (tx, rx) = mpsc::channel();
    host.ask_pair(ticket, &dev, &name, &p.code, tx);
    let deadline = Instant::now() + PAIR_WAIT;
    let mut phone: Option<bool> = None;
    let mine = loop {
        if phone.is_none() {
            phone = prx.try_recv().ok();
        }
        if phone == Some(false) {
            host.pair_cancelled(ticket, "Association refusée ou annulée sur le téléphone.");
            return Err("refusé par le téléphone".into());
        }
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(b) => break b,
            Err(mpsc::RecvTimeoutError::Disconnected) => break false,
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() > deadline => {
                host.pair_cancelled(ticket, "Délai dépassé : recommence l'association.");
                return Err("délai".into());
            }
            Err(_) => {}
        }
    };
    let _ = seal.send(&mut w, &json!({"op": if mine { "ok" } else { "no" }}));
    if !mine {
        host.pair_cancelled(ticket, "");
        return Err("refusé sur le PC".into());
    }
    let phone = phone.or_else(|| prx.recv_timeout(deadline.saturating_duration_since(Instant::now()) + Duration::from_secs(15)).ok());
    if phone != Some(true) {
        host.pair_cancelled(ticket, "Le téléphone n'a pas confirmé le code.");
        return Err("non confirmé".into());
    }
    // la clé est gardée avant de prévenir le téléphone : il peut synchroniser tout de suite
    host.paired(ticket, &dev, &name, p.key);
    seal.send(&mut w, &json!({"op": "saved"})).map_err(e)
}

fn serve_sync(first: Value, mut r: TcpStream, mut w: TcpStream, host: &dyn Host) -> Result<(), String> {
    let e = |x: io::Error| x.to_string();
    let dev = first["dev"].as_str().unwrap_or("").to_string();
    let nc: [u8; 16] = unhex_n(&first["nc"]).ok_or("demande mal formée")?;
    let Some(key) = host.key_for(&dev) else {
        let _ = write_json(&mut w, &json!({"op": "unknown"}));
        return Err("appareil inconnu".into());
    };
    let ns = random_bytes::<16>();
    write_json(&mut w, &json!({"op": "hello", "ns": hex(&ns)})).map_err(e)?;
    let (mut seal, mut open) = session(&key, &nc, &ns, false);
    r.set_read_timeout(Some(Duration::from_secs(60))).map_err(e)?;
    let req = open.recv(&mut r).map_err(e)?;
    let resp = host.exchange(&dev, req).unwrap_or_else(|| json!({"op": "error", "error": "RustNgo est occupé sur le PC, réessaie."}));
    seal.send(&mut w, &resp).map_err(e)
}

/// Réponse à un téléphone qui cherche RustNgo sur le réseau.
pub fn discovery_answer(packet: &[u8], id: &str, name: &str) -> Option<Vec<u8>> {
    (packet == DISCOVERY_ASK).then(|| json!({"rng": "sync", "v": VERSION, "id": id, "name": name, "port": PORT}).to_string().into_bytes())
}

// ---------------------------------------------------------------- client (téléphone)

fn connect(addr: &str) -> Result<TcpStream, String> {
    let with_port = if addr.contains(':') { addr.to_string() } else { format!("{addr}:{PORT}") };
    let addrs: Vec<SocketAddr> = with_port.to_socket_addrs().map_err(|_| format!("Adresse « {addr} » incorrecte"))?.collect();
    let mut last = String::from("adresse introuvable");
    for a in addrs {
        match TcpStream::connect_timeout(&a, Duration::from_secs(5)) {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                let _ = s.set_write_timeout(Some(Duration::from_secs(30)));
                let _ = s.set_read_timeout(Some(Duration::from_secs(20)));
                return Ok(s);
            }
            Err(x) => last = x.to_string(),
        }
    }
    Err(format!(
        "Impossible de joindre le PC ({last}). Vérifie que RustNgo est ouvert sur le PC, que la synchronisation y est activée et que les deux appareils sont sur le même Wi-Fi."
    ))
}

fn server_error(v: &Value) -> String {
    match v["op"].as_str() {
        Some("closed") => "Sur le PC, ouvre RustNgo > Synchronisation et clique sur « Associer un téléphone », puis réessaie.".into(),
        Some("unknown") => "Ce téléphone n'est plus associé au PC : associe-le à nouveau.".into(),
        Some("error") => v["error"].as_str().unwrap_or("erreur du PC").to_string(),
        _ => "Réponse inattendue du PC".into(),
    }
}

/// Association commencée : le code est à comparer avec celui affiché par le PC.
pub struct PairPending {
    r: TcpStream,
    w: TcpStream,
    seal: Sealer,
    open: Opener,
    key: [u8; 32],
    pub code: String,
    pub pc_id: String,
    pub pc_name: String,
}

pub fn pair_start(addr: &str, my_id: &str, my_name: &str) -> Result<PairPending, String> {
    let e = |x: io::Error| format!("Connexion coupée ({x})");
    let s = connect(addr)?;
    let mut r = s.try_clone().map_err(e)?;
    let mut w = s;
    let pc = PairClient::new();
    write_json(&mut w, &json!({"v": VERSION, "op": "pair", "dev": my_id, "name": clean_name(my_name), "commit": pc.commit()})).map_err(e)?;
    let resp = read_json(&mut r).map_err(e)?;
    if resp["op"] != "pair" {
        return Err(server_error(&resp));
    }
    let spub: [u8; 32] = unhex_n(&resp["pub"]).ok_or("Réponse du PC mal formée")?;
    let pc_id = resp["id"].as_str().unwrap_or("").to_string();
    if !valid_id(&pc_id) {
        return Err("Réponse du PC mal formée".into());
    }
    write_json(&mut w, &json!({"op": "reveal", "pub": hex(&pc.public)})).map_err(e)?;
    let p = pc.finish(&spub).ok_or("Clé du PC refusée")?;
    let (seal, open) = session(&p.key, &pc.public, &spub, true);
    Ok(PairPending { r, w, seal, open, key: p.key, code: p.code, pc_id, pc_name: clean_name(resp["name"].as_str().unwrap_or("")) })
}

impl PairPending {
    /// Réponse de l'utilisateur du téléphone, puis attente de celle du PC. Donne la clé à garder.
    pub fn finish(mut self, accept: bool) -> Result<[u8; 32], String> {
        let e = |x: io::Error| format!("Connexion coupée ({x})");
        let _ = self.r.set_read_timeout(Some(PAIR_WAIT + Duration::from_secs(20)));
        self.seal.send(&mut self.w, &json!({"op": if accept { "ok" } else { "no" }})).map_err(e)?;
        if !accept {
            return Err("Association annulée".into());
        }
        let v = self.open.recv(&mut self.r).map_err(e)?;
        if v["op"] != "ok" {
            return Err("L'association a été refusée sur le PC.".into());
        }
        // le PC confirme qu'il a gardé la clé
        let v = self.open.recv(&mut self.r).map_err(e)?;
        if v["op"] == "saved" {
            Ok(self.key)
        } else {
            Err("Le PC n'a pas pu terminer l'association.".into())
        }
    }
}

/// Un échange complet avec le PC : envoie `payload`, renvoie la réponse du PC.
pub fn exchange(addr: &str, my_id: &str, key: &[u8; 32], payload: &Value) -> Result<Value, String> {
    let e = |x: io::Error| format!("Connexion coupée ({x})");
    let s = connect(addr)?;
    let mut r = s.try_clone().map_err(e)?;
    let mut w = s;
    let nc = random_bytes::<16>();
    write_json(&mut w, &json!({"v": VERSION, "op": "hello", "dev": my_id, "nc": hex(&nc)})).map_err(e)?;
    let resp = read_json(&mut r).map_err(e)?;
    if resp["op"] != "hello" {
        return Err(server_error(&resp));
    }
    let ns: [u8; 16] = unhex_n(&resp["ns"]).ok_or("Réponse du PC mal formée")?;
    let (mut seal, mut open) = session(key, &nc, &ns, true);
    seal.send(&mut w, payload).map_err(e)?;
    let _ = r.set_read_timeout(Some(Duration::from_secs(60)));
    let v = open.recv(&mut r).map_err(|x| if x.kind() == io::ErrorKind::InvalidData { "Clé refusée : associe à nouveau le téléphone.".to_string() } else { e(x) })?;
    if v["op"] == "error" {
        return Err(server_error(&v));
    }
    Ok(v)
}

/// PC trouvés sur le réseau local (message envoyé à tout le réseau, réponses attendues `wait`).
pub fn discover(wait: Duration) -> Vec<Value> {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else { return Vec::new() };
    let _ = sock.set_broadcast(true);
    let _ = sock.send_to(DISCOVERY_ASK, ("255.255.255.255", DISCOVERY_PORT));
    let end = Instant::now() + wait;
    let mut out: Vec<Value> = Vec::new();
    let mut buf = [0u8; 1024];
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        let _ = sock.set_read_timeout(Some(left.max(Duration::from_millis(10))));
        let Ok((n, from)) = sock.recv_from(&mut buf) else { break };
        let Ok(v) = serde_json::from_slice::<Value>(&buf[..n]) else { continue };
        let id = v["id"].as_str().unwrap_or("");
        if v["rng"] != "sync" || !valid_id(id) || out.iter().any(|o| o["id"] == id) {
            continue;
        }
        let port = v["port"].as_u64().filter(|p| *p > 0 && *p < 65536).unwrap_or(PORT as u64);
        out.push(json!({"id": id, "name": clean_name(v["name"].as_str().unwrap_or("")), "addr": format!("{}:{}", from.ip(), port)}));
    }
    out
}

#[cfg(test)]
mod essais {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[test]
    fn codes_identiques_et_cle_partagee() {
        let c = PairClient::new();
        let s = PairServer::new();
        let pc = c.finish(&s.public).unwrap();
        let ps = s.finish(&c.public, &c.commit()).unwrap();
        assert_eq!(pc, ps);
        assert_eq!(pc.code.len(), 7);
        // une autre clé que celle annoncée est refusée
        let autre = PairClient::new();
        assert!(s.finish(&autre.public, &c.commit()).is_none());
        // clé nulle (point faible) refusée
        assert!(c.finish(&[0u8; 32]).is_none());
    }

    #[test]
    fn chiffrement_et_rejeu() {
        let k = random_bytes::<32>();
        let (mut cs, mut co) = session(&k, b"aaaa", b"bbbb", true);
        let (mut ss, mut so) = session(&k, b"aaaa", b"bbbb", false);
        let m1 = cs.seal(b"un");
        let m2 = cs.seal(b"deux");
        assert_eq!(so.open(&m1).unwrap(), b"un");
        assert!(so.open(&m1).is_none(), "rejeu refusé");
        assert_eq!(so.open(&m2).unwrap(), b"deux");
        let mut abime = ss.seal(b"retour");
        abime[0] ^= 1;
        assert!(co.open(&abime).is_none(), "message modifié refusé");
        // mauvaise clé de session
        let (_, mut autre) = session(&k, b"aaaa", b"cccc", true);
        assert!(autre.open(&ss.seal(b"x")).is_none());
    }

    #[test]
    fn fusion_des_favoris() {
        let b = |u: &str| SyncBm { url: u.into(), title: u.into(), ts: 1 };
        // première fois : tout est réuni
        let m = merge_bookmarks(&[b("https://a/"), b("https://b/")], &[b("https://b/"), b("https://c/")], &HashSet::new());
        assert_eq!(m.result.iter().map(|x| x.url.as_str()).collect::<Vec<_>>(), ["https://a/", "https://b/", "https://c/"]);
        assert_eq!(m.add_local, vec![b("https://c/")]);
        assert!(m.remove_local.is_empty());
        // ensuite : « b » retiré sur le téléphone, « a » retiré sur le PC, « d » ajouté sur le téléphone
        let base: HashSet<String> = ["https://a/", "https://b/", "https://c/"].iter().map(|s| s.to_string()).collect();
        let m = merge_bookmarks(&[b("https://b/"), b("https://c/")], &[b("https://a/"), b("https://c/"), b("https://d/")], &base);
        assert_eq!(m.remove_local, vec!["https://b/".to_string()]);
        assert_eq!(m.add_local, vec![b("https://d/")]);
        assert_eq!(m.result.iter().map(|x| x.url.as_str()).collect::<Vec<_>>(), ["https://c/", "https://d/"]);
    }

    #[test]
    fn fusion_des_lectures() {
        let mut r = Reading::default();
        r.update("site/serie-a", "A ch. 3", "https://site/serie-a/3", 0.5);
        let ts_a = r.items[0].ts;
        let remote = vec![
            SyncRead { series: "site/serie-a".into(), name: "A".into(), num: 2.0, url: "https://site/serie-a/2".into(), title: "".into(), frac: 0.1, ts: ts_a - 10 },
            SyncRead { series: "site/serie-b".into(), name: "B".into(), num: 7.0, url: "https://site/serie-b/7".into(), title: "B ch. 7".into(), frac: 0.4, ts: ts_a + 10 },
        ];
        assert!(merge_reading(&mut r, &clean_reading(remote)));
        assert_eq!(r.items.len(), 2);
        assert_eq!(r.items[0].series, "site/serie-b", "la plus récente en tête");
        assert_eq!(r.items[1].url, "https://site/serie-a/3", "la position plus ancienne du téléphone ne remplace pas");
    }

    struct Pc {
        open: bool,
        accept: bool,
        keys: Mutex<Vec<(String, [u8; 32])>>,
        events: Mutex<Vec<String>>,
    }

    impl Host for Pc {
        fn me(&self) -> (String, String) {
            ("0123456789abcdef0123456789abcdef".into(), "PC-test".into())
        }
        fn pairing_open(&self) -> bool {
            self.open
        }
        fn ask_pair(&self, _t: u64, _dev: &str, name: &str, code: &str, answer: mpsc::Sender<bool>) {
            self.events.lock().unwrap().push(format!("demande {name} {code}"));
            let _ = answer.send(self.accept);
        }
        fn pair_cancelled(&self, _t: u64, why: &str) {
            self.events.lock().unwrap().push(format!("annulé {why}"));
        }
        fn paired(&self, _t: u64, dev: &str, _name: &str, key: [u8; 32]) {
            self.keys.lock().unwrap().push((dev.to_string(), key));
        }
        fn key_for(&self, dev: &str) -> Option<[u8; 32]> {
            self.keys.lock().unwrap().iter().find(|(d, _)| d == dev).map(|(_, k)| *k)
        }
        fn exchange(&self, _dev: &str, req: Value) -> Option<Value> {
            Some(json!({"op": "done", "echo": req["bookmarks"].as_array().map(|a| a.len())}))
        }
    }

    fn server(pc: Arc<Pc>, n: usize) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            for s in l.incoming().take(n) {
                let pc = pc.clone();
                std::thread::spawn(move || {
                    let _ = serve(s.unwrap(), &*pc);
                });
            }
        });
        addr
    }

    #[test]
    fn association_puis_echange() {
        let pc = Arc::new(Pc { open: true, accept: true, keys: Mutex::new(Vec::new()), events: Mutex::new(Vec::new()) });
        let addr = server(pc.clone(), 3);
        let me = new_device_id();
        let p = pair_start(&addr, &me, "Téléphone\u{7} test").unwrap();
        assert_eq!(p.pc_name, "PC-test");
        let code = p.code.clone();
        let key = p.finish(true).unwrap();
        // le PC a montré le même code et gardé la même clé avant de répondre
        assert_eq!(pc.events.lock().unwrap()[0], format!("demande Téléphone test {code}"));
        assert_eq!(pc.keys.lock().unwrap()[0], (me.clone(), key));
        let v = exchange(&addr, &me, &key, &json!({"op": "sync", "bookmarks": [1, 2, 3]})).unwrap();
        assert_eq!(v["echo"], 3);
        // mauvaise clé : refusée
        assert!(exchange(&addr, &me, &random_bytes::<32>(), &json!({})).is_err());
    }

    #[test]
    fn association_fermee_ou_refusee() {
        let ferme = Arc::new(Pc { open: false, accept: true, keys: Mutex::new(Vec::new()), events: Mutex::new(Vec::new()) });
        let addr = server(ferme, 1);
        let err = pair_start(&addr, &new_device_id(), "x").err().unwrap();
        assert!(err.contains("Associer un téléphone"), "{err}");
        let refuse = Arc::new(Pc { open: true, accept: false, keys: Mutex::new(Vec::new()), events: Mutex::new(Vec::new()) });
        let addr = server(refuse.clone(), 2);
        let p = pair_start(&addr, &new_device_id(), "x").unwrap();
        assert!(p.finish(true).is_err());
        assert!(refuse.keys.lock().unwrap().is_empty());
        // appareil inconnu
        let err = exchange(&addr, &new_device_id(), &random_bytes::<32>(), &json!({})).err().unwrap();
        assert!(err.contains("plus associé"), "{err}");
    }

    #[test]
    fn decouverte() {
        assert!(discovery_answer(b"autre chose", "x", "y").is_none());
        let a = discovery_answer(DISCOVERY_ASK, "0123456789abcdef0123456789abcdef", "PC").unwrap();
        let v: Value = serde_json::from_slice(&a).unwrap();
        assert_eq!(v["port"], PORT);
    }
}
