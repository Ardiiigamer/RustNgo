//! Passages sponsorisés des vidéos YouTube, signalés par la communauté SponsorBlock
//! (sponsor.ajay.app). Seuls les 4 premiers caractères de l'empreinte SHA-256 de l'identifiant de
//! la vidéo sont envoyés : le service ne sait pas quelle vidéo est regardée.

use serde::Serialize;
use sha2::{Digest, Sha256};

/// Catégories passées : sponsor, autopromotion, rappel « abonne-toi / like ».
pub const CATEGORIES: &[&str] = &["sponsor", "selfpromo", "interaction"];

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub category: String,
}

/// Identifiant de vidéo YouTube valable (11 caractères, lettres, chiffres, - et _).
pub fn valid_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Adresse de la demande : préfixe d'empreinte, jamais l'identifiant lui-même.
pub fn request_url(id: &str) -> String {
    let d = Sha256::digest(id.as_bytes());
    let hex: String = d.iter().take(2).map(|b| format!("{b:02x}")).collect();
    let cats: Vec<String> = CATEGORIES.iter().map(|c| format!("%22{c}%22")).collect();
    format!("https://sponsor.ajay.app/api/skipSegments/{hex}?categories=%5B{}%5D", cats.join(","))
}

/// Passages de la vidéo `id` dans la réponse (qui en contient d'autres vidéos ayant le même préfixe).
pub fn segments_for(id: &str, body: &str) -> Vec<Segment> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else { return Vec::new() };
    let Some(arr) = v.as_array() else { return Vec::new() };
    let mut out = Vec::new();
    for vid in arr.iter().filter(|x| x["videoID"].as_str() == Some(id)) {
        for s in vid["segments"].as_array().into_iter().flatten().take(50) {
            let cat = s["category"].as_str().unwrap_or("");
            let seg = &s["segment"];
            let (a, b) = (seg[0].as_f64().unwrap_or(-1.0), seg[1].as_f64().unwrap_or(-1.0));
            if CATEGORIES.contains(&cat) && a >= 0.0 && b > a + 1.0 && b < 24.0 * 3600.0 {
                out.push(Segment { start: a, end: b, category: cat.to_string() });
            }
        }
    }
    out.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empreinte_et_passages() {
        assert!(valid_id("dQw4w9WgXcQ"));
        assert!(!valid_id("dQw4w9WgXc"));
        assert!(!valid_id("dQw4w9WgX/Q"));
        let u = request_url("dQw4w9WgXcQ");
        assert!(u.starts_with("https://sponsor.ajay.app/api/skipSegments/"));
        assert!(!u.contains("dQw4w9WgXcQ"));
        let prefix = &u["https://sponsor.ajay.app/api/skipSegments/".len()..][..4];
        assert!(prefix.chars().all(|c| c.is_ascii_hexdigit()));
        let body = r#"[{"videoID":"autreVideo1","segments":[{"category":"sponsor","segment":[1,30]}]},
                       {"videoID":"dQw4w9WgXcQ","segments":[{"category":"selfpromo","segment":[200.5,230]},{"category":"sponsor","segment":[12.0,61.4]},{"category":"music_offtopic","segment":[0,10]},{"category":"sponsor","segment":[5,5.2]}]}]"#;
        let s = segments_for("dQw4w9WgXcQ", body);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].start, 12.0);
        assert_eq!(s[1].category, "selfpromo");
        assert!(segments_for("dQw4w9WgXcQ", "pas du json").is_empty());
    }
}
