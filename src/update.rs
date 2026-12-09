//! Mises à jour automatiques depuis les versions publiées sur GitHub (page « Releases » du dépôt).
//! RustNgo télécharge seulement le fichier de son système (`RustNgo.exe` sous Windows,
//! `RustNgo-linux-x86_64` sous Linux, `RustNgo-android.apk` sous Android) d'une version plus
//! récente, et vérifie son empreinte SHA-256 (donnée par GitHub, ou fichier `<nom>.sha256` de la
//! version) avant de l'installer.

use sha2::{Digest, Sha256};

/// Fichier de la version publiée qui correspond à ce système.
#[cfg(target_os = "android")]
pub const ASSET: &str = "RustNgo-android.apk";
#[cfg(all(target_os = "linux", not(target_os = "android")))]
pub const ASSET: &str = "RustNgo-linux-x86_64";
#[cfg(not(any(target_os = "android", target_os = "linux")))]
pub const ASSET: &str = "RustNgo.exe";

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Release {
    pub version: (u32, u32, u32),
    pub tag: String,
    pub exe_url: String,
    /// empreinte annoncée par GitHub pour le fichier (« sha256:… »)
    pub digest: Option<String>,
    /// fichier d'empreinte joint à la version
    pub sha_url: Option<String>,
}

/// « v0.3.3 », « 0.3.3 » → (0, 3, 3)
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    // « v0.3.7 », mais aussi « RustNgo_v0.3.7 » ou « RustNgo-0.3.7 » : le numéro commence au premier chiffre
    let s = &s.trim()[s.trim().find(|c: char| c.is_ascii_digit())?..];
    let mut it = s.split(['.', '-', '+']).map(|x| x.parse::<u32>().ok());
    Some((it.next()??, it.next()??, it.next().flatten().unwrap_or(0)))
}

/// Adresse de l'API pour « https://github.com/Propriétaire/Dépôt ».
pub fn api_url(repo: &str) -> Option<String> {
    let rest = repo.trim_end_matches('/').strip_prefix("https://github.com/")?;
    let mut parts = rest.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if !ok(owner) || !ok(name) {
        return None;
    }
    Some(format!("https://api.github.com/repos/{owner}/{name}/releases/latest"))
}

/// Adresse de la liste des versions publiées (pour choisir une version, y compris plus ancienne).
pub fn list_url(repo: &str) -> Option<String> {
    api_url(repo).map(|u| u.trim_end_matches("/latest").to_string() + "?per_page=40")
}

/// Version publiée, telle que la montre la liste des versions.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Listed {
    pub tag: String,
    #[serde(skip)]
    pub version: (u32, u32, u32),
    pub name: String,
    /// date de publication (« 2026-12-09 »)
    pub date: String,
    /// début des notes de version
    pub notes: String,
    pub prerelease: bool,
    #[serde(skip)]
    pub release: Release,
}

/// Toutes les versions publiées qui ont le fichier de ce système, de la plus récente à la plus ancienne.
pub fn parse_releases(json: &str) -> Vec<Listed> {
    parse_releases_for(json, ASSET)
}

pub fn parse_releases_for(json: &str, asset: &str) -> Vec<Listed> {
    let Ok(serde_json::Value::Array(arr)) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    let mut out: Vec<Listed> = arr
        .iter()
        .filter(|v| !v["draft"].as_bool().unwrap_or(false))
        .filter_map(|v| {
            let pre = v["prerelease"].as_bool().unwrap_or(false);
            // une pré-version reste choisissable à la main
            let mut copy = v.clone();
            copy["prerelease"] = serde_json::Value::Bool(false);
            let rel = parse_release_for(&copy.to_string(), asset)?;
            let notes: String = v["body"].as_str().unwrap_or("").chars().take(400).collect();
            Some(Listed {
                tag: rel.tag.clone(),
                version: rel.version,
                name: v["name"].as_str().unwrap_or("").chars().take(120).collect(),
                date: v["published_at"].as_str().unwrap_or("").chars().take(10).collect(),
                notes,
                prerelease: pre,
                release: rel,
            })
        })
        .collect();
    out.sort_by(|a, b| b.version.cmp(&a.version));
    out
}

/// Dernière version publiée, avec le lien du fichier de ce système (rien si la version n'en a pas).
pub fn parse_release(json: &str) -> Option<Release> {
    parse_release_for(json, ASSET)
}

pub fn parse_release_for(json: &str, asset: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v["draft"].as_bool().unwrap_or(false) || v["prerelease"].as_bool().unwrap_or(false) {
        return None;
    }
    let tag = v["tag_name"].as_str()?.to_string();
    let version = parse_version(&tag)?;
    let assets = v["assets"].as_array()?;
    let exe = assets.iter().find(|a| a["name"].as_str() == Some(asset))?;
    let exe_url = exe["browser_download_url"].as_str()?.to_string();
    if !exe_url.starts_with("https://github.com/") {
        return None;
    }
    let digest = exe["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|d| d.to_ascii_lowercase()).filter(|d| is_hex64(d));
    let sha_url = assets
        .iter()
        .find(|a| a["name"].as_str() == Some(format!("{asset}.sha256").as_str()))
        .and_then(|a| a["browser_download_url"].as_str())
        .filter(|u| u.starts_with("https://github.com/"))
        .map(String::from);
    Some(Release { version, tag, exe_url, digest, sha_url })
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Empreinte lue dans un fichier « <empreinte>  RustNgo.exe ».
pub fn sha_from_file(text: &str) -> Option<String> {
    let h = text.split_whitespace().next()?.to_ascii_lowercase();
    is_hex64(&h).then_some(h)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Le fichier téléchargé est-il bien celui annoncé, et un programme de ce système ?
pub fn verify(bytes: &[u8], expected: &str) -> bool {
    verify_for(bytes, expected, ASSET)
}

pub fn verify_for(bytes: &[u8], expected: &str, asset: &str) -> bool {
    let magic: &[u8] = if asset.ends_with(".exe") {
        b"MZ"
    } else if asset.ends_with(".apk") {
        b"PK"
    } else {
        b"\x7fELF"
    };
    bytes.len() > 1_000_000 && bytes.starts_with(magic) && sha256_hex(bytes) == expected.to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_et_depot() {
        assert_eq!(parse_version("v0.3.3"), Some((0, 3, 3)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("beta"), None);
        assert!(parse_version("v0.3.10") > parse_version("v0.3.9"));
        assert_eq!(api_url("https://github.com/Ardiiigamer/RustNgo").as_deref(), Some("https://api.github.com/repos/Ardiiigamer/RustNgo/releases/latest"));
        assert_eq!(api_url("https://evil.example/x/y"), None);
    }

    #[test]
    fn lecture_d_une_version_publiee() {
        let json = r#"{"tag_name":"v0.3.3","draft":false,"prerelease":false,"assets":[
            {"name":"RustNgo-windows-x64.zip","browser_download_url":"https://github.com/A/R/releases/download/v0.3.3/RustNgo-windows-x64.zip"},
            {"name":"RustNgo.exe","digest":"sha256:ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789","browser_download_url":"https://github.com/A/R/releases/download/v0.3.3/RustNgo.exe"},
            {"name":"RustNgo.exe.sha256","browser_download_url":"https://github.com/A/R/releases/download/v0.3.3/RustNgo.exe.sha256"}]}"#;
        let r = parse_release_for(json, "RustNgo.exe").unwrap();
        assert_eq!(r.version, (0, 3, 3));
        assert_eq!(r.digest.as_deref(), Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"));
        assert!(r.sha_url.is_some());
        // sans RustNgo.exe, ou pré-version : rien
        assert!(parse_release_for(&json.replace("\"RustNgo.exe\"", "\"autre.exe\""), "RustNgo.exe").is_none());
        assert!(parse_release_for(&json.replace("\"prerelease\":false", "\"prerelease\":true"), "RustNgo.exe").is_none());
        // lien hors de GitHub refusé
        assert!(parse_release_for(&json.replace("https://github.com/A/R/releases/download/v0.3.3/RustNgo.exe\"", "https://evil.example/RustNgo.exe\""), "RustNgo.exe").is_none());
        assert_eq!(sha_from_file("ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789  RustNgo.exe\n").as_deref(), Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"));
        let mut exe = b"MZ".to_vec();
        exe.resize(1_100_000, 7);
        assert!(verify_for(&exe, &sha256_hex(&exe), "RustNgo.exe"));
        assert!(!verify_for(&exe, &"0".repeat(64), "RustNgo.exe"));
        // un programme Windows n'est pas accepté comme appli Android ou programme Linux
        assert!(!verify_for(&exe, &sha256_hex(&exe), "RustNgo-android.apk"));
        assert!(!verify_for(&exe, &sha256_hex(&exe), "RustNgo-linux-x86_64"));
    }

    #[test]
    fn liste_des_versions() {
        let one = |tag: &str, pre: bool| format!(r#"{{"tag_name":"{tag}","name":"RustNgo {tag}","published_at":"2026-12-09T03:00:00Z","body":"Notes {tag}","draft":false,"prerelease":{pre},"assets":[
            {{"name":"RustNgo.exe","digest":"sha256:{}","browser_download_url":"https://github.com/A/R/releases/download/{tag}/RustNgo.exe"}}]}}"#, "ab".repeat(32));
        let json = format!("[{},{},{},{}]", one("v0.3.7", false), one("v0.3.10", true), one("v0.3.5", false), r#"{"tag_name":"v0.2.0","assets":[]}"#);
        let l = parse_releases_for(&json, "RustNgo.exe");
        assert_eq!(l.iter().map(|x| x.tag.as_str()).collect::<Vec<_>>(), vec!["v0.3.10", "v0.3.7", "v0.3.5"]);
        assert!(l[0].prerelease);
        assert_eq!(l[1].date, "2026-12-09");
        assert_eq!(list_url("https://github.com/A/R").as_deref(), Some("https://api.github.com/repos/A/R/releases?per_page=40"));
        assert!(parse_releases("pas du json").is_empty());
    }

    #[test]
    fn fichier_de_chaque_systeme() {
        let json = r#"{"tag_name":"v0.4.0","draft":false,"prerelease":false,"assets":[
            {"name":"RustNgo.exe","browser_download_url":"https://github.com/A/R/releases/download/v0.4.0/RustNgo.exe"},
            {"name":"RustNgo-android.apk","digest":"sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","browser_download_url":"https://github.com/A/R/releases/download/v0.4.0/RustNgo-android.apk"},
            {"name":"RustNgo-linux-x86_64","browser_download_url":"https://github.com/A/R/releases/download/v0.4.0/RustNgo-linux-x86_64"},
            {"name":"RustNgo-linux-x86_64.sha256","browser_download_url":"https://github.com/A/R/releases/download/v0.4.0/RustNgo-linux-x86_64.sha256"}]}"#;
        let a = parse_release_for(json, "RustNgo-android.apk").unwrap();
        assert!(a.exe_url.ends_with("/RustNgo-android.apk") && a.digest.is_some() && a.sha_url.is_none());
        let l = parse_release_for(json, "RustNgo-linux-x86_64").unwrap();
        assert!(l.exe_url.ends_with("/RustNgo-linux-x86_64") && l.sha_url.as_deref().unwrap().ends_with(".sha256"));
        let mut elf = b"\x7fELF".to_vec();
        elf.resize(1_200_000, 1);
        assert!(verify_for(&elf, &sha256_hex(&elf), "RustNgo-linux-x86_64"));
        let mut apk = b"PK\x03\x04".to_vec();
        apk.resize(1_200_000, 2);
        assert!(verify_for(&apk, &sha256_hex(&apk), "RustNgo-android.apk"));
    }

    #[test]
    fn etiquettes_avec_nom() {
        assert_eq!(parse_version("RustNgo_v0.3.7"), Some((0, 3, 7)));
        assert_eq!(parse_version("RustNgo-1.2.0"), Some((1, 2, 0)));
        assert_eq!(parse_version("v0.3.10"), Some((0, 3, 10)));
        assert_eq!(parse_version("sans-numero"), None);
    }
}
