//! Filtre réseau local (mandataire HTTP sur 127.0.0.1) : chaque connexion du moteur Edge passe ici,
//! les domaines publicitaires / pisteurs sont refusés avant même d'être contactés.
//! Indépendant de l'événement WebResourceRequested de WebView2 (qui ne se déclenche pas chez certains).

use adblock::Engine;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::Duration;

#[derive(Default)]
pub struct ProxyState {
    pub engine: RwLock<Option<Arc<Engine>>>,
    pub enabled: AtomicBool,
    /// Le site de l'onglet actif est exclu du blocage
    pub allow_all: AtomicBool,
    pub blocked: AtomicU64,
    pub connections: AtomicU64,
    pub recent: Mutex<VecDeque<String>>,
    /// Sites ouverts dans les onglets : jamais coupés (domaine principal)
    pub first_party: RwLock<HashSet<String>>,
    /// Script PAC servi au moteur Edge (prêt quand Some)
    pac: Mutex<Option<Arc<String>>>,
    pac_ready: Condvar,
    pub pac_served: AtomicU64,
    waker: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
    wake_pending: AtomicBool,
    cache: Mutex<HashMap<String, bool>>,
}

/// Domaine principal approximatif (exemple.co.uk → exemple.co.uk, www.exemple.fr → exemple.fr).
pub fn site_of(host: &str) -> String {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    // adresse IP : gardée entière
    if h.parse::<std::net::IpAddr>().is_ok() || h.contains(':') {
        return h;
    }
    let labels: Vec<&str> = h.split('.').collect();
    if labels.len() <= 2 {
        return h;
    }
    let n = labels.len();
    let sld = labels[n - 2];
    let take = if labels[n - 1].len() == 2 && matches!(sld, "co" | "com" | "net" | "org" | "gouv" | "gov" | "ac" | "edu" | "ne" | "or" | "asso") { 3 } else { 2 };
    labels[n - take.min(n)..].join(".")
}

impl ProxyState {
    pub fn set_engine(&self, e: Arc<Engine>) {
        if let Ok(mut w) = self.engine.write() {
            *w = Some(e);
        }
        if let Ok(mut c) = self.cache.lock() {
            c.clear();
        }
    }

    pub fn set_pac(&self, pac: String) {
        if let Ok(mut g) = self.pac.lock() {
            *g = Some(Arc::new(pac));
        }
        self.pac_ready.notify_all();
    }

    fn wait_pac(&self) -> Option<Arc<String>> {
        let g = self.pac.lock().ok()?;
        let (g, _) = self.pac_ready.wait_timeout_while(g, Duration::from_secs(10), |p| p.is_none()).ok()?;
        g.clone()
    }

    /// Ajoute un site visité (jamais retiré pendant la session : peu nombreux).
    pub fn add_first_party(&self, url_or_host: &str) {
        let host = rustngo::util::host_of(url_or_host);
        if host.is_empty() {
            return;
        }
        let site = site_of(&host);
        if self.first_party.read().map(|f| f.contains(&site)).unwrap_or(true) {
            return;
        }
        if let Ok(mut w) = self.first_party.write() {
            w.insert(site);
        }
    }

    /// Réveille la fenêtre quand une connexion est coupée (pour le compteur du bouclier)
    pub fn set_waker(&self, f: Box<dyn Fn() + Send + Sync>) {
        let _ = self.waker.set(f);
    }

    pub fn recent_blocked(&self) -> Vec<String> {
        self.recent.lock().map(|r| r.iter().cloned().collect()).unwrap_or_default()
    }

    fn host_blocked(&self, host: &str) -> bool {
        if !self.enabled.load(Ordering::Relaxed) || self.allow_all.load(Ordering::Relaxed) {
            return false;
        }
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() || host == "localhost" || host.ends_with(".localhost") || host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
            return false;
        }
        // Site ouvert dans un onglet : jugé « première partie » (les règles $third-party ne s'y appliquent pas)
        let fp = self.first_party.read().map(|f| f.contains(&site_of(&host))).unwrap_or(false);
        let key = format!("{}{host}", if fp { '1' } else { '0' });
        if let Some(v) = self.cache.lock().ok().and_then(|c| c.get(&key).copied()) {
            return v;
        }
        // On ne coupe la connexion que si le domaine entier est bloqué, quel que soit le type de contenu.
        let verdict = match self.engine.read().ok().and_then(|g| g.clone()) {
            Some(engine) => {
                let url = format!("https://{host}/");
                let src = if fp { url.clone() } else { "https://rustngo-filtre.invalid/".to_string() };
                ["script", "image", "subdocument", "xmlhttprequest"]
                    .iter()
                    .all(|t| rustngo::filters::should_block(&engine, &url, &src, t))
            }
            None => false,
        };
        if let Ok(mut c) = self.cache.lock() {
            if c.len() > 20_000 {
                c.clear();
            }
            c.insert(key, verdict);
        }
        verdict
    }

    pub fn woke(&self) {
        self.wake_pending.store(false, Ordering::Relaxed);
    }

    fn note_blocked(&self, host: &str) {
        self.blocked.fetch_add(1, Ordering::Relaxed);
        if !self.wake_pending.swap(true, Ordering::Relaxed) {
            if let Some(w) = self.waker.get() {
                w();
            }
        }
        if let Ok(mut r) = self.recent.lock() {
            r.retain(|h| h != host);
            r.push_front(host.to_string());
            r.truncate(60);
        }
    }
}

/// Démarre le filtre ; renvoie le port d'écoute (fixe si possible, pour garder les mêmes
/// paramètres du moteur Edge d'un lancement à l'autre).
pub fn start(state: Arc<ProxyState>) -> std::io::Result<u16> {
    let listener = (47321..47331)
        .find_map(|p| TcpListener::bind(("127.0.0.1", p)).ok())
        .map(Ok)
        .unwrap_or_else(|| TcpListener::bind(("127.0.0.1", 0)))?;
    let port = listener.local_addr()?.port();
    std::thread::Builder::new().name("filtre-reseau".into()).spawn(move || {
        for conn in listener.incoming() {
            let Ok(client) = conn else { continue };
            let st = state.clone();
            // 512 Ko : la première vérification d'un domaine peut compiler une expression régulière (récursive)
            let _ = std::thread::Builder::new().stack_size(512 * 1024).spawn(move || {
                st.connections.fetch_add(1, Ordering::Relaxed);
                let _ = handle(client, &st);
            });
        }
    })?;
    Ok(port)
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4)
}

fn split_host_port(s: &str, default_port: u16) -> (String, u16) {
    if let Some(rest) = s.strip_prefix('[') {
        // [IPv6]:port
        if let Some((h, p)) = rest.split_once("]:") {
            return (h.to_string(), p.parse().unwrap_or(default_port));
        }
        return (rest.trim_end_matches(']').to_string(), default_port);
    }
    match s.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => (h.to_string(), p.parse().unwrap_or(default_port)),
        _ => (s.to_string(), default_port),
    }
}

fn connect(host: &str, port: u16) -> std::io::Result<TcpStream> {
    let addrs: Vec<SocketAddr> = (host, port).to_socket_addrs()?.collect();
    let mut last = std::io::Error::new(std::io::ErrorKind::NotFound, "adresse introuvable");
    for a in addrs {
        match TcpStream::connect_timeout(&a, Duration::from_secs(15)) {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn tunnel(client: TcpStream, upstream: TcpStream) {
    let _ = client.set_read_timeout(None);
    let _ = upstream.set_read_timeout(None);
    let (Ok(mut c2), Ok(mut u2)) = (client.try_clone(), upstream.try_clone()) else { return };
    let down = std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
        let mut u = upstream;
        let _ = std::io::copy(&mut u, &mut c2);
        let _ = c2.shutdown(Shutdown::Write);
    });
    let mut c = client;
    let _ = std::io::copy(&mut c, &mut u2);
    let _ = u2.shutdown(Shutdown::Write);
    if let Ok(t) = down {
        let _ = t.join();
    }
}

fn refuse(mut client: TcpStream) -> std::io::Result<()> {
    client.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
    let _ = client.shutdown(Shutdown::Both);
    Ok(())
}

fn handle(mut client: TcpStream, st: &ProxyState) -> std::io::Result<()> {
    let _ = client.set_nodelay(true);
    client.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let n = client.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(e) = find_head_end(&buf) {
            break e;
        }
        if buf.len() > 64 * 1024 {
            return refuse(client);
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let first = head.lines().next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");

    if method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = split_host_port(target, 443);
        if st.host_blocked(&host) {
            st.note_blocked(&host);
            return refuse(client);
        }
        let mut upstream = match connect(&host, port) {
            Ok(u) => u,
            Err(_) => {
                client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
                return Ok(());
            }
        };
        client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
        if buf.len() > head_end {
            upstream.write_all(&buf[head_end..])?;
        }
        tunnel(client, upstream);
        return Ok(());
    }

    // Script PAC demandé par le moteur Edge
    if method == "GET" && target == "/rustngo.pac" {
        let body = st.wait_pac().map(|p| p.to_string()).unwrap_or_else(|| "function FindProxyForURL(u,h){return \"DIRECT\";}".into());
        st.pac_served.fetch_add(1, Ordering::Relaxed);
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
        client.write_all(head.as_bytes())?;
        client.write_all(body.as_bytes())?;
        let _ = client.shutdown(Shutdown::Both);
        return Ok(());
    }

    // HTTP en clair : « GET http://hote/chemin HTTP/1.1 »
    let Some(rest) = target.strip_prefix("http://") else {
        return refuse(client);
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = split_host_port(authority, 80);
    if st.host_blocked(&host) {
        st.note_blocked(&host);
        return refuse(client);
    }
    let mut upstream = match connect(&host, port) {
        Ok(u) => u,
        Err(_) => {
            client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
            return Ok(());
        }
    };
    // Réécrit la requête (forme « origine ») et ferme la connexion après la réponse,
    // pour que chaque nouvelle requête repasse par le filtre.
    let mut out = format!("{} {} {}\r\n", method, path, parts.next().unwrap_or("HTTP/1.1"));
    for line in head.lines().skip(1) {
        let l = line.to_ascii_lowercase();
        if line.is_empty() || l.starts_with("proxy-connection:") || l.starts_with("connection:") || l.starts_with("keep-alive:") {
            continue;
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out.push_str("Connection: close\r\n\r\n");
    upstream.write_all(out.as_bytes())?;
    if buf.len() > head_end {
        upstream.write_all(&buf[head_end..])?;
    }
    tunnel(client, upstream);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_port() {
        assert_eq!(split_host_port("ex.com:443", 80), ("ex.com".into(), 443));
        assert_eq!(split_host_port("ex.com", 80), ("ex.com".into(), 80));
        assert_eq!(split_host_port("[::1]:8080", 80), ("::1".into(), 8080));
        assert_eq!(site_of("www.exemple.fr"), "exemple.fr");
        assert_eq!(site_of("a.b.exemple.co.uk"), "exemple.co.uk");
        assert_eq!(site_of("v2.streaming.example"), "streaming.example");
        assert_eq!(site_of("127.0.0.1"), "127.0.0.1");
        assert_eq!(site_of("[::1]"), "[::1]");
    }
}
