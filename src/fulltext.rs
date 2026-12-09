//! Recherche dans l'historique par le contenu des pages : le texte des pages visitées est gardé
//! dans un index SQLite (FTS5) sur le disque du PC, pour retrouver une page à partir d'un mot
//! qu'elle contenait. Rien n'est envoyé ailleurs ; l'index suit l'historique (mêmes durées,
//! mêmes suppressions).

use rusqlite::{params, Connection};
use serde::Serialize;
use std::path::Path;

/// Texte gardé par page (assez pour retrouver une page, sans garder les longs articles entiers).
pub const MAX_TEXT: usize = 20_000;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Hit {
    pub url: String,
    pub title: String,
    /// extrait autour des mots trouvés ; les mots trouvés sont entre \u{1} et \u{2}
    pub snippet: String,
    pub ts: u64,
}

pub struct PageIndex {
    db: Connection,
}

impl PageIndex {
    pub fn open(path: &Path) -> Option<Self> {
        let db = Connection::open(path).ok()?;
        Self::init(db)
    }

    pub fn open_in_memory() -> Option<Self> {
        Self::init(Connection::open_in_memory().ok()?)
    }

    fn init(db: Connection) -> Option<Self> {
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             CREATE VIRTUAL TABLE IF NOT EXISTS pages USING fts5(
                url UNINDEXED, title, body, ts UNINDEXED,
                tokenize = 'unicode61 remove_diacritics 2'
             );",
        )
        .ok()?;
        Some(Self { db })
    }

    /// Garde (ou remplace) le texte d'une page.
    pub fn put(&self, url: &str, title: &str, body: &str, ts: u64) {
        let body: String = body.chars().take(MAX_TEXT).collect();
        let title: String = title.chars().take(300).collect();
        let _ = self.db.execute("DELETE FROM pages WHERE url = ?1", params![url]);
        let _ = self.db.execute("INSERT INTO pages (url, title, body, ts) VALUES (?1, ?2, ?3, ?4)", params![url, title, body, ts as i64]);
    }

    /// Pages dont le texte contient tous les mots cherchés (début de mot, sans tenir compte des
    /// accents ni des majuscules), les plus pertinentes d'abord.
    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        let Some(q) = fts_query(query) else { return Vec::new() };
        let Ok(mut st) = self.db.prepare(
            "SELECT url, title, snippet(pages, 2, char(1), char(2), '…', 14), ts FROM pages
             WHERE pages MATCH ?1 ORDER BY rank LIMIT ?2",
        ) else {
            return Vec::new();
        };
        let rows = st.query_map(params![q, limit as i64], |r| {
            Ok(Hit { url: r.get(0)?, title: r.get(1)?, snippet: r.get(2)?, ts: r.get::<_, i64>(3)? as u64 })
        });
        match rows {
            Ok(rows) => rows.flatten().collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn remove(&self, url: &str) {
        let _ = self.db.execute("DELETE FROM pages WHERE url = ?1", params![url]);
    }

    /// Oublie les pages vues entre `from` et `to` (millisecondes).
    pub fn remove_range(&self, from: u64, to: u64) {
        let _ = self.db.execute("DELETE FROM pages WHERE ts >= ?1 AND ts <= ?2", params![from as i64, to as i64]);
    }

    /// Oublie ce qui est plus ancien que `before` (durée de conservation de l'historique).
    pub fn prune_before(&self, before: u64) {
        let _ = self.db.execute("DELETE FROM pages WHERE ts < ?1", params![before as i64]);
    }

    pub fn clear(&self) {
        let _ = self.db.execute("DELETE FROM pages", []);
        let _ = self.db.execute_batch("VACUUM;");
    }

    pub fn count(&self) -> usize {
        self.db.query_row("SELECT count(*) FROM pages", [], |r| r.get::<_, i64>(0)).map(|n| n as usize).unwrap_or(0)
    }
}

/// « chat noir » → `"chat"* "noir"*` : chaque mot, au début d'un mot de la page.
/// Les signes de la syntaxe FTS5 tapés par l'utilisateur ne sont pas interprétés.
pub fn fts_query(q: &str) -> Option<String> {
    let words: Vec<String> = q
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(8)
        .map(|w| format!("\"{}\"*", w.to_lowercase()))
        .collect();
    if words.is_empty() {
        None
    } else {
        Some(words.join(" "))
    }
}

/// Sites dont le texte n'est jamais gardé (messageries, banques, administrations…), en plus des
/// pages où l'on tape un mot de passe.
pub fn sensitive_host(host: &str, extra: &[String]) -> bool {
    const MAIL: &[&str] = &[
        "mail.google.com",
        "outlook.live.com",
        "outlook.office.com",
        "outlook.office365.com",
        "mail.yahoo.com",
        "mail.proton.me",
        "webmail",
        "messagerie",
        "web.whatsapp.com",
        "messenger.com",
        "discord.com",
    ];
    let h = host.to_ascii_lowercase();
    if MAIL.iter().any(|m| h == *m || h.ends_with(&format!(".{m}")) || (!m.contains('.') && h.contains(m))) {
        return true;
    }
    extra.iter().any(|p| crate::util::host_matches(&h, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retrouve_une_page_par_son_texte() {
        let ix = PageIndex::open_in_memory().expect("FTS5 disponible");
        ix.put("https://a.fr/recette", "Recette", "La tarte aux pommes de grand-mère, très simple.", 1000);
        ix.put("https://b.fr/velo", "Vélo", "Réparer une chambre à air de vélo électrique.", 2000);
        // début de mot, sans accents ni majuscules
        let h = ix.search("velo electr", 10);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].url, "https://b.fr/velo");
        assert!(h[0].snippet.contains('\u{1}'));
        assert_eq!(ix.search("POMME", 10)[0].url, "https://a.fr/recette");
        // tous les mots
        assert!(ix.search("pomme velo", 10).is_empty());
        // la syntaxe de recherche tapée n'est pas interprétée
        let _ = ix.search("\"x\" OR NEAR(", 10);
        assert!(ix.search("   ", 10).is_empty());
        // remplacer, oublier
        ix.put("https://a.fr/recette", "Recette", "Gâteau au chocolat", 3000);
        assert!(ix.search("pomme", 10).is_empty());
        ix.remove_range(2500, 3500);
        assert!(ix.search("chocolat", 10).is_empty());
        ix.prune_before(2500);
        assert_eq!(ix.count(), 0);
    }

    #[test]
    fn requete_et_sites_sensibles() {
        assert_eq!(fts_query("chat noir").as_deref(), Some("\"chat\"* \"noir\"*"));
        assert_eq!(fts_query("\"a\" OR b*").as_deref(), Some("\"a\"* \"or\"* \"b\"*"));
        assert_eq!(fts_query("--"), None);
        assert!(sensitive_host("mail.google.com", &[]));
        assert!(sensitive_host("webmail.free.fr", &[]));
        assert!(sensitive_host("www.impots.gouv.fr", &["impots.gouv.fr".to_string()]));
        assert!(!sensitive_host("fr.wikipedia.org", &[]));
    }
}
