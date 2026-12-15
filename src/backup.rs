//! Sauvegarde complète de RustNgo dans un seul fichier JSON (lisible, et réutilisable sur un autre PC,
//! sous Linux ou Android) : réglages, favoris, bibliothèque de scans, reprise de lecture, mémoire de la
//! traduction des scans, onglets et, au choix, l'historique. Les secrets (clé Travelpayouts, jeton
//! d'accès Claude) n'y sont jamais : ils restent chiffrés pour ce compte Windows.

use crate::library::Library;
use crate::store::{Bookmark, HistoryEntry, Reading, Session, Settings};
use serde::{Deserialize, Serialize};

pub const FORMAT: &str = "rustngo-sauvegarde";

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Backup {
    pub format: String,
    pub version: u32,
    pub app: String,
    pub created: u64,
    pub settings: Option<Settings>,
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<HistoryEntry>,
    pub library: Option<Library>,
    pub reading: Option<Reading>,
    pub session: Option<Session>,
    /// mémoire de la traduction des scans (noms, corrections), telle quelle
    pub scans: Option<serde_json::Value>,
}

/// Ce qu'une restauration a ajouté (pour l'avis).
#[derive(Debug, Default, PartialEq)]
pub struct Restored {
    pub settings: bool,
    pub bookmarks: usize,
    pub history: usize,
    pub series: usize,
    pub reading: usize,
}

impl Restored {
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.settings {
            parts.push("réglages".to_string());
        }
        let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n > 1 { many } else { one });
        if self.bookmarks > 0 {
            parts.push(plural(self.bookmarks, "favori", "favoris"));
        }
        if self.series > 0 {
            parts.push(plural(self.series, "série suivie", "séries suivies"));
        }
        if self.reading > 0 {
            parts.push(plural(self.reading, "lecture en cours", "lectures en cours"));
        }
        if self.history > 0 {
            parts.push(plural(self.history, "page d'historique", "pages d'historique"));
        }
        if parts.is_empty() {
            "rien de nouveau (tout y était déjà)".into()
        } else {
            parts.join(", ")
        }
    }
}

/// Lit un fichier de sauvegarde ; refuse ce qui n'en est pas une.
pub fn parse(text: &str) -> Result<Backup, String> {
    let b: Backup = serde_json::from_str(text).map_err(|_| "ce fichier n'est pas une sauvegarde RustNgo".to_string())?;
    if b.format != FORMAT {
        return Err("ce fichier n'est pas une sauvegarde RustNgo".into());
    }
    if b.version > 1 {
        return Err("sauvegarde faite par une version plus récente de RustNgo : mets RustNgo à jour d'abord".into());
    }
    Ok(b)
}

/// Fusion de la bibliothèque : séries absentes ajoutées, lecture la plus avancée gardée.
pub fn merge_library(cur: &mut Library, other: Library) -> usize {
    let mut added = 0;
    for f in other.items {
        match cur.items.iter_mut().find(|x| x.series == f.series) {
            Some(x) => {
                if f.read_num > x.read_num {
                    x.read_num = f.read_num;
                    x.read_url = f.read_url.clone();
                    x.read_ts = f.read_ts;
                }
                if f.latest_num > x.latest_num {
                    x.latest_num = f.latest_num;
                    x.latest_url = f.latest_url.clone();
                }
                for c in f.chapters {
                    if !x.chapters.iter().any(|(n, _)| *n == c.0) {
                        x.chapters.push(c);
                    }
                }
                x.chapters.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            }
            None => {
                cur.items.push(f);
                added += 1;
            }
        }
    }
    added
}

/// Fusion de la reprise de lecture : la position la plus récente de chaque série.
pub fn merge_reading(cur: &mut Reading, other: Reading) -> usize {
    let mut added = 0;
    for r in other.items {
        match cur.items.iter_mut().find(|x| x.series == r.series) {
            Some(x) if r.ts > x.ts => *x = r,
            Some(_) => {}
            None => {
                cur.items.push(r);
                added += 1;
            }
        }
    }
    cur.items.sort_by(|a, b| b.ts.cmp(&a.ts));
    cur.items.truncate(150);
    added
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{ChapterInfo, Library};

    #[test]
    fn aller_retour_et_fusion() {
        let mut lib = Library::default();
        lib.follow(&ChapterInfo { series: "s/a".into(), name: "A".into(), num: 3.0, url: "https://s/a/3".into(), series_url: "https://s/a".into(), ..Default::default() });
        let b = Backup {
            format: FORMAT.into(),
            version: 1,
            app: "0.3.3".into(),
            created: 1,
            settings: Some(Settings::default()),
            bookmarks: vec![Bookmark { url: "https://x.fr/".into(), title: "X".into(), folder: String::new(), added: 1, icon: String::new() }],
            library: Some(lib),
            ..Default::default()
        };
        let text = serde_json::to_string(&b).unwrap();
        let back = parse(&text).expect("sauvegarde relue");
        assert_eq!(back.bookmarks.len(), 1);
        // la lecture la plus avancée l'emporte, les séries absentes sont ajoutées
        let mut cur = Library::default();
        cur.follow(&ChapterInfo { series: "s/a".into(), name: "A".into(), num: 1.0, url: "https://s/a/1".into(), ..Default::default() });
        assert_eq!(merge_library(&mut cur, back.library.unwrap()), 0);
        assert_eq!(cur.items[0].read_num, 3.0);
        assert!(parse("{\"format\":\"autre\"}").is_err());
        assert!(parse("pas du json").is_err());
        assert!(parse(&text.replace("\"version\":1", "\"version\":9")).is_err());
        assert_eq!(Restored { bookmarks: 2, series: 1, ..Default::default() }.summary(), "2 favoris, 1 série suivie");
    }
}
