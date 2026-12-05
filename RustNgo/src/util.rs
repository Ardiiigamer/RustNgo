use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Encodage « pourcent » pour une requête de recherche.
pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Hôte d'une URL, en minuscules, sans « www. ».
pub fn host_of(url: &str) -> String {
    let rest = match url.find("://") {
        Some(i) => &url[i + 3..],
        None => return String::new(),
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let mut host = &rest[..end];
    if let Some(i) = host.rfind('@') {
        host = &host[i + 1..];
    }
    if !host.starts_with('[') {
        if let Some(i) = host.rfind(':') {
            host = &host[..i];
        }
    }
    let host = host.to_ascii_lowercase();
    host.strip_prefix("www.").map(str::to_string).unwrap_or(host)
}

/// Vrai si `host` correspond à `pattern` (domaine exact ou sous-domaine).
/// `pattern` peut contenir des `*` (ex. `*banque*`).
pub fn host_matches(host: &str, pattern: &str) -> bool {
    let p = pattern.trim().to_ascii_lowercase();
    let p = p.strip_prefix("www.").unwrap_or(&p);
    if p.is_empty() {
        return false;
    }
    if p.contains('*') {
        return wildcard(host, p);
    }
    host == p || host.ends_with(&format!(".{p}"))
}

fn wildcard(text: &str, pat: &str) -> bool {
    let parts: Vec<&str> = pat.split('*').collect();
    let mut pos = 0usize;
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if i == 0 {
            if !text.starts_with(part) {
                return false;
            }
            pos = part.len();
        } else if let Some(found) = text[pos..].find(part) {
            pos += found + part.len();
        } else {
            return false;
        }
    }
    match parts.last() {
        Some(last) if !last.is_empty() => text.ends_with(last),
        _ => true,
    }
}

pub fn search_url(engine: &str, query: &str) -> String {
    let base = match engine {
        "duckduckgo" => "https://duckduckgo.com/?q=",
        "qwant" => "https://www.qwant.com/?q=",
        "bing" => "https://www.bing.com/search?q=",
        "ecosia" => "https://www.ecosia.org/search?q=",
        "brave" => "https://search.brave.com/search?q=",
        _ => "https://www.google.com/search?q=",
    };
    format!("{base}{}", percent_encode(query))
}

/// Transforme ce qui est tapé dans la barre d'adresse en URL.
pub fn to_url(input: &str, engine: &str) -> String {
    let t = input.trim();
    if t.is_empty() {
        return String::new();
    }
    let lower = t.to_ascii_lowercase();
    if lower.contains("://") || lower.starts_with("about:") || lower.starts_with("edge:") || lower.starts_with("data:") {
        return t.to_string();
    }
    let looks_like_host = !t.contains(char::is_whitespace)
        && (t.contains('.') || lower.starts_with("localhost"))
        && !t.ends_with('.')
        && !t.starts_with('.');
    if looks_like_host {
        let scheme = if lower.starts_with("localhost") || lower.starts_with("127.") || lower.starts_with("192.168.") {
            "http://"
        } else {
            "https://"
        };
        return format!("{scheme}{t}");
    }
    search_url(engine, t)
}

pub fn human_size(bytes: u64) -> String {
    const U: [&str; 5] = ["o", "Ko", "Mo", "Go", "To"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} o")
    } else {
        format!("{:.1} {}", v, U[i]).replace('.', ",")
    }
}

/// Comparaison en temps constant (pour les jetons).
pub fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        } as u32;
        buf = buf << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

/// Décode une URL `data:<mime>;base64,<données>` → (mime, octets).
pub fn decode_data_url(url: &str) -> Option<(String, Vec<u8>)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, data) = rest.split_once(',')?;
    let mime = meta.split(';').next().unwrap_or("text/plain");
    let bytes = if meta.ends_with(";base64") { b64_decode(data)? } else { data.as_bytes().to_vec() };
    Some((if mime.is_empty() { "text/plain".into() } else { mime.into() }, bytes))
}

/// Adresse web publique d'après sa forme : http(s), nom de domaine complet ou adresse IP publique.
/// Refuse localhost, les noms sans point (machines du réseau local), les adresses IP privées et les
/// écritures numériques détournées (« 2130706433 », « 0x7f.1 », « 127.1 » valent 127.0.0.1).
pub fn public_url(url: &str) -> bool {
    let Some(host) = url_host(url) else { return false };
    if host.is_empty() || host == "localhost" || [".localhost", ".local", ".internal", ".lan", ".home", ".arpa", ".corp", ".intranet"].iter().any(|s| host.ends_with(s)) {
        return false;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return ip_public(ip);
    }
    let numeric = host.chars().any(|c| c.is_ascii_digit()) && host.chars().all(|c| c.is_ascii_hexdigit() || c == '.' || c == 'x');
    !numeric && host.contains('.') && !host.ends_with('.') && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// Nom de serveur (en minuscules) d'une adresse http(s), sans port ni identifiants.
pub fn url_host(url: &str) -> Option<String> {
    let lower = url.get(..8)?.to_ascii_lowercase();
    let rest = if lower.starts_with("https://") { &url[8..] } else if lower.starts_with("http://") { &url[7..] } else { return None };
    let auth = rest.split(['/', '?', '#', '\\']).next().unwrap_or("");
    let host = auth.rsplit('@').next().unwrap_or("");
    let host = if let Some(v6) = host.strip_prefix('[') { v6.split(']').next().unwrap_or("") } else { host.split(':').next().unwrap_or("") };
    Some(host.trim_end_matches('.').to_ascii_lowercase())
}

/// Toutes les adresses du serveur sont publiques (résolution faite ici, juste avant la requête).
pub fn resolves_public(url: &str) -> bool {
    use std::net::ToSocketAddrs;
    let Some(host) = url_host(url) else { return false };
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return ip_public(ip);
    }
    match (host.as_str(), 443u16).to_socket_addrs() {
        Ok(addrs) => {
            let list: Vec<std::net::SocketAddr> = addrs.collect();
            !list.is_empty() && list.iter().all(|a| ip_public(a.ip()))
        }
        Err(_) => false,
    }
}

pub fn ip_public(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private() || v.is_loopback() || v.is_link_local() || v.is_unspecified() || v.is_broadcast() || v.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (o[1] & 0xC0) == 64)
                || o[0] >= 240
                || (o[0] == 198 && (o[1] & 0xFE) == 18)
                || (o[0] == 192 && o[1] == 0 && o[2] == 0))
        }
        std::net::IpAddr::V6(v) => {
            if let Some(v4) = v.to_ipv4_mapped() {
                return ip_public(std::net::IpAddr::V4(v4));
            }
            let s0 = v.segments()[0];
            !(v.is_loopback() || v.is_unspecified() || v.is_multicast() || (s0 & 0xfe00) == 0xfc00 || (s0 & 0xffc0) == 0xfe80)
        }
    }
}

/// Adresse complète d'une redirection (« Location » absolue, relative au site ou au dossier).
pub fn join_url(base: &str, loc: &str) -> Option<String> {
    let loc = loc.trim();
    let lower = loc.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(loc.to_string());
    }
    let scheme_end = base.find("://")? + 3;
    if let Some(rest) = loc.strip_prefix("//") {
        return Some(format!("{}{rest}", &base[..scheme_end]));
    }
    let path_start = base[scheme_end..].find('/').map(|i| i + scheme_end).unwrap_or(base.len());
    if loc.starts_with('/') {
        return Some(format!("{}{loc}", &base[..path_start]));
    }
    let clean = base.split(['?', '#']).next().unwrap_or(base);
    let dir_end = clean.rfind('/').filter(|i| *i >= path_start).map(|i| i + 1);
    Some(match dir_end {
        Some(e) => format!("{}{loc}", &clean[..e]),
        None => format!("{clean}/{loc}"),
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn adresses_publiques() {
        for ok in ["https://cdn.atsu.moe/x/1.avif", "http://example.com:8080/a.jpg", "https://8.8.8.8/i.png", "https://user@site.fr/p"] {
            assert!(public_url(ok), "{ok}");
        }
        for bad in ["http://localhost/a", "http://127.0.0.1/", "http://192.168.1.1/cam.jpg", "http://10.0.0.5/", "http://[::1]/", "http://[fe80::1]/",
            "http://2130706433/", "http://0x7f000001/", "http://127.1/", "http://router/", "http://nas.local/x", "file:///C:/x",
            "http://169.254.169.254/latest", "http://100.64.0.1/", "http://[::ffff:192.168.0.1]/", "http://box.lan/", "javascript:alert(1)"] {
            assert!(!public_url(bad), "{bad}");
        }
    }

    #[test]
    fn redirections() {
        assert_eq!(join_url("https://a.com/x/y.jpg?q=1", "z.jpg").as_deref(), Some("https://a.com/x/z.jpg"));
        assert_eq!(join_url("https://a.com/x/y.jpg", "/r/1.jpg").as_deref(), Some("https://a.com/r/1.jpg"));
        assert_eq!(join_url("https://a.com/x", "//b.net/i.png").as_deref(), Some("https://b.net/i.png"));
        assert_eq!(join_url("https://a.com", "http://192.168.0.1/").as_deref(), Some("http://192.168.0.1/"));
        assert_eq!(join_url("https://a.com", "i.png").as_deref(), Some("https://a.com/i.png"));
    }
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(to_url("example.com", "google"), "https://example.com");
        assert_eq!(to_url("http://a.b/c", "google"), "http://a.b/c");
        assert_eq!(to_url("chat gpt", "duckduckgo"), "https://duckduckgo.com/?q=chat+gpt");
        assert_eq!(to_url("localhost:8080", "google"), "http://localhost:8080");
        assert!(to_url("météo mâcon", "google").starts_with("https://www.google.com/search?q=m%C3%A9t"));
    }

    #[test]
    fn hosts() {
        assert_eq!(host_of("https://www.YouTube.com/watch?v=1"), "youtube.com");
        assert_eq!(host_of("https://user@m.site.fr:8443/x"), "m.site.fr");
        assert!(host_matches("m.youtube.com", "youtube.com"));
        assert!(!host_matches("notyoutube.com", "youtube.com"));
        assert!(host_matches("particuliers.mabanque.fr", "*banque*"));
        assert!(host_matches("paypal.com", "paypal.*"));
        assert_eq!(human_size(1536), "1,5 Ko");
        assert!(ct_eq("abc", "abc") && !ct_eq("abc", "abd"));
        for t in ["", "a", "ab", "abc", "abcd", "RustNgo é"] {
            assert_eq!(b64_decode(&b64_encode(t.as_bytes())).unwrap(), t.as_bytes());
        }
        assert_eq!(decode_data_url("data:text/javascript;base64,KCk7").unwrap(), ("text/javascript".to_string(), b"();".to_vec()));
    }
}
