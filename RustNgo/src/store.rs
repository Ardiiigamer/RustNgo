//! Réglages, historique, téléchargements et session, stockés en JSON.

use crate::util::now_ms;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const DAY_MS: u64 = 86_400_000;

pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Écriture atomique (fichier temporaire puis renommage).
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(value)?)?;
    fs::rename(&tmp, path)
}

// ---------------------------------------------------------------- Réglages

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub search_engine: String,
    pub homepage: String,
    pub restore_session: bool,
    // Bloqueur
    pub adblock_enabled: bool,
    pub adblock_youtube: bool,
    pub adblock_allowlist: Vec<String>,
    /// Faire aussi passer les images / médias / polices par le bloqueur (plus complet, un peu plus lent).
    pub adblock_images: bool,
    /// Règles ajoutées par l'utilisateur (ex. « ||domaine^$third-party »).
    pub user_rules: Vec<String>,
    // Performances
    pub suspend_after_min: u32,
    pub discard_after_min: u32,
    pub cache_max_mb: u32,
    // Confidentialité
    /// -1 = toujours, 0 = session uniquement (rien sur le disque), n = n jours
    pub history_days: i32,
    pub clear_cache_on_exit: bool,
    /// Supprime les cookies à la fermeture, sauf ceux des sites de confiance.
    pub clear_cookies_on_exit: bool,
    pub trusted_sites: Vec<String>,
    /// "off" | "balanced" | "strict" (protection anti-pistage d'Edge)
    pub tracking_prevention: String,
    pub hide_cookie_banners: bool,
    // Téléchargements
    pub downloads_clean_days: u32,
    pub private_downloads_delete: bool,
    pub use_recycle_bin: bool,
    // Claude
    pub claude_enabled: bool,
    pub claude_allow_actions: bool,
    pub claude_blocked_sites: Vec<String>,
    // Sécurité des sites (contrôle passif)
    pub security_checks: bool,
    pub security_ignored: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            search_engine: "google".into(),
            homepage: "https://www.google.com".into(),
            restore_session: true,
            adblock_enabled: true,
            adblock_youtube: true,
            adblock_allowlist: vec![],
            adblock_images: false,
            user_rules: vec![],
            suspend_after_min: 5,
            discard_after_min: 30,
            cache_max_mb: 250,
            history_days: 30,
            clear_cache_on_exit: false,
            clear_cookies_on_exit: false,
            trusted_sites: vec![],
            tracking_prevention: "balanced".into(),
            hide_cookie_banners: true,
            downloads_clean_days: 0,
            private_downloads_delete: true,
            use_recycle_bin: true,
            claude_enabled: false,
            claude_allow_actions: false,
            security_checks: true,
            security_ignored: Vec::new(),
            claude_blocked_sites: vec![
                "*banque*".into(),
                "*bank*".into(),
                "paypal.com".into(),
                "impots.gouv.fr".into(),
                "ameli.fr".into(),
                "caf.fr".into(),
                "franceconnect.gouv.fr".into(),
                "accounts.google.com".into(),
                "login.live.com".into(),
            ],
        }
    }
}

// ---------------------------------------------------------------- Historique

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub ts: u64,
}

#[derive(Default, Debug)]
pub struct History {
    pub entries: Vec<HistoryEntry>,
    pub dirty: bool,
}

pub const HISTORY_MAX: usize = 20_000;

impl History {
    pub fn load(path: &Path, days: i32) -> Self {
        if days == 0 {
            let _ = fs::remove_file(path);
            return Self::default();
        }
        let mut h = Self { entries: load_json(path), dirty: false };
        h.prune(days, now_ms());
        h
    }

    pub fn add(&mut self, url: &str, title: &str, ts: u64) {
        if url.is_empty() || url.starts_with("about:") || url.starts_with("data:") {
            return;
        }
        if let Some(last) = self.entries.last_mut() {
            if last.url == url {
                if !title.is_empty() {
                    last.title = title.to_string();
                }
                last.ts = ts;
                self.dirty = true;
                return;
            }
        }
        self.entries.push(HistoryEntry { url: url.into(), title: title.into(), ts });
        if self.entries.len() > HISTORY_MAX {
            let excess = self.entries.len() - HISTORY_MAX;
            self.entries.drain(..excess);
        }
        self.dirty = true;
    }

    /// Met à jour le titre de la dernière visite de cette URL.
    pub fn set_title(&mut self, url: &str, title: &str) {
        if let Some(e) = self.entries.iter_mut().rev().take(50).find(|e| e.url == url) {
            if e.title != title {
                e.title = title.into();
                self.dirty = true;
            }
        }
    }

    pub fn prune(&mut self, days: i32, now: u64) {
        if days > 0 {
            let limit = now.saturating_sub(days as u64 * DAY_MS);
            let before = self.entries.len();
            self.entries.retain(|e| e.ts >= limit);
            if self.entries.len() != before {
                self.dirty = true;
            }
        }
    }

    /// Supprime les entrées dans l'intervalle [from, to].
    pub fn clear_range(&mut self, from: u64, to: u64) {
        let before = self.entries.len();
        self.entries.retain(|e| e.ts < from || e.ts > to);
        self.dirty |= self.entries.len() != before;
    }

    pub fn remove(&mut self, url: &str, ts: u64) {
        let before = self.entries.len();
        self.entries.retain(|e| !(e.url == url && e.ts == ts));
        self.dirty |= self.entries.len() != before;
    }

    /// Recherche (les plus récentes d'abord).
    pub fn search(&self, query: &str, limit: usize) -> Vec<&HistoryEntry> {
        let q = query.trim().to_lowercase();
        self.entries
            .iter()
            .rev()
            .filter(|e| q.is_empty() || e.url.to_lowercase().contains(&q) || e.title.to_lowercase().contains(&q))
            .take(limit)
            .collect()
    }

    /// Suggestions pour la barre d'adresse : URL distinctes, les plus visitées d'abord.
    pub fn suggest(&self, query: &str, limit: usize) -> Vec<(String, String)> {
        let q = query.trim().to_lowercase();
        if q.len() < 2 {
            return vec![];
        }
        let mut counts: std::collections::HashMap<&str, (usize, &str, u64)> = Default::default();
        for e in &self.entries {
            if e.url.to_lowercase().contains(&q) || e.title.to_lowercase().contains(&q) {
                let c = counts.entry(&e.url).or_insert((0, &e.title, 0));
                c.0 += 1;
                c.2 = c.2.max(e.ts);
                if !e.title.is_empty() {
                    c.1 = &e.title;
                }
            }
        }
        let mut v: Vec<_> = counts.into_iter().collect();
        v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(b.1 .2.cmp(&a.1 .2)));
        v.into_iter().take(limit).map(|(u, (_, t, _))| (u.to_string(), t.to_string())).collect()
    }

    pub fn save(&mut self, path: &Path, days: i32) {
        if days == 0 {
            let _ = fs::remove_file(path);
        } else if self.dirty {
            let _ = save_json(path, &self.entries);
        }
        self.dirty = false;
    }
}

// ---------------------------------------------------------------- Téléchargements

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum DlState {
    Progress,
    Done,
    Failed,
    Cancelled,
    /// Fichier supprimé du disque (l'entrée reste dans la liste)
    Deleted,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Download {
    pub id: u64,
    pub url: String,
    pub path: String,
    pub name: String,
    pub total: u64,
    pub received: u64,
    pub state: DlState,
    pub private: bool,
    /// Téléchargement privé que l'utilisateur veut garder
    pub keep: bool,
    pub started: u64,
    pub finished: u64,
}

#[derive(Default, Debug)]
pub struct Downloads {
    pub items: Vec<Download>,
    pub next_id: u64,
    pub dirty: bool,
}

impl Downloads {
    pub fn load(path: &Path) -> Self {
        let mut items: Vec<Download> = load_json(path);
        for d in &mut items {
            if d.state == DlState::Progress {
                d.state = DlState::Failed;
            }
        }
        let next_id = items.iter().map(|d| d.id).max().unwrap_or(0) + 1;
        Self { items, next_id, dirty: false }
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Download> {
        self.items.iter_mut().find(|d| d.id == id)
    }

    pub fn active_count(&self) -> usize {
        self.items.iter().filter(|d| d.state == DlState::Progress).count()
    }

    /// Fichiers terminés (non privés) plus vieux que `days` jours (0 = tous).
    pub fn cleanable(&self, days: u32, now: u64) -> Vec<u64> {
        let limit = now.saturating_sub(days as u64 * DAY_MS);
        self.items
            .iter()
            .filter(|d| d.state == DlState::Done && (days == 0 || d.finished <= limit))
            .map(|d| d.id)
            .collect()
    }

    /// Téléchargements privés à supprimer en fin de session privée.
    pub fn private_to_delete(&self) -> Vec<u64> {
        self.items
            .iter()
            .filter(|d| d.private && !d.keep && matches!(d.state, DlState::Done | DlState::Progress))
            .map(|d| d.id)
            .collect()
    }

    pub fn save(&mut self, path: &Path) {
        if self.dirty {
            // Les téléchargements privés non conservés ne laissent aucune trace sur le disque.
            let persisted: Vec<&Download> = self.items.iter().filter(|d| !d.private || d.keep).collect();
            let _ = save_json(path, &persisted);
            self.dirty = false;
        }
    }
}

// ---------------------------------------------------------------- Favoris

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    /// Dossier (ex. « Barre de favoris / Jeux »)
    #[serde(default)]
    pub folder: String,
    pub added: u64,
}

#[derive(Default, Debug)]
pub struct Bookmarks {
    pub items: Vec<Bookmark>,
    pub dirty: bool,
}

impl Bookmarks {
    pub fn load(path: &Path) -> Self {
        Self { items: load_json(path), dirty: false }
    }

    pub fn contains(&self, url: &str) -> bool {
        !url.is_empty() && self.items.iter().any(|b| b.url == url)
    }

    /// Ajoute ou retire ; renvoie vrai si la page est maintenant dans les favoris.
    pub fn toggle(&mut self, url: &str, title: &str, now: u64) -> bool {
        self.dirty = true;
        if self.contains(url) {
            self.items.retain(|b| b.url != url);
            false
        } else {
            self.items.push(Bookmark { url: url.into(), title: title.into(), folder: String::new(), added: now });
            true
        }
    }

    pub fn remove(&mut self, url: &str) {
        let before = self.items.len();
        self.items.retain(|b| b.url != url);
        self.dirty |= before != self.items.len();
    }

    /// Ajoute des favoris importés (sans doublons). Renvoie le nombre ajouté.
    pub fn merge(&mut self, imported: Vec<Bookmark>) -> usize {
        let mut seen: std::collections::HashSet<String> = self.items.iter().map(|b| b.url.clone()).collect();
        let mut n = 0;
        for b in imported {
            if seen.insert(b.url.clone()) {
                self.items.push(b);
                n += 1;
            }
        }
        self.dirty |= n > 0;
        n
    }

    pub fn save(&mut self, path: &Path) {
        if self.dirty {
            let _ = save_json(path, &self.items);
            self.dirty = false;
        }
    }
}

impl History {
    /// Fusionne un historique importé (doublons exacts ignorés), en gardant l'ordre chronologique.
    pub fn merge(&mut self, imported: Vec<HistoryEntry>, days: i32, now: u64) -> usize {
        let mut seen: std::collections::HashSet<(String, u64)> = self.entries.iter().map(|e| (e.url.clone(), e.ts)).collect();
        let before = self.entries.len();
        for e in imported {
            if e.url.starts_with("http") && seen.insert((e.url.clone(), e.ts)) {
                self.entries.push(e);
            }
        }
        self.entries.sort_by_key(|e| e.ts);
        self.prune(days, now);
        if self.entries.len() > HISTORY_MAX {
            let excess = self.entries.len() - HISTORY_MAX;
            self.entries.drain(..excess);
        }
        self.dirty = true;
        self.entries.len().saturating_sub(before)
    }
}

// ---------------------------------------------------------------- Session

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct SessionTab {
    pub url: String,
    pub title: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Session {
    pub tabs: Vec<SessionTab>,
    pub active: usize,
}

/// Dossiers de RustNgo.
#[derive(Clone, Debug)]
pub struct Paths {
    pub config: PathBuf,
    pub data: PathBuf,
}

impl Paths {
    pub fn settings(&self) -> PathBuf {
        self.config.join("settings.json")
    }
    pub fn history(&self) -> PathBuf {
        self.config.join("history.json")
    }
    pub fn downloads(&self) -> PathBuf {
        self.config.join("downloads.json")
    }
    pub fn session(&self) -> PathBuf {
        self.config.join("session.json")
    }
    pub fn bookmarks(&self) -> PathBuf {
        self.config.join("bookmarks.json")
    }
    pub fn claude_token(&self) -> PathBuf {
        self.config.join("claude-token.txt")
    }
    pub fn claude_log(&self) -> PathBuf {
        self.config.join("claude-log.json")
    }
    pub fn webview(&self) -> PathBuf {
        self.data.join("WebView2")
    }
    pub fn filters(&self) -> PathBuf {
        self.data.join("filters")
    }
    pub fn pending_clear(&self) -> PathBuf {
        self.data.join("pending-clear.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_rules() {
        let mut h = History::default();
        let now = 100 * DAY_MS;
        h.add("https://a.fr", "A", now - 40 * DAY_MS);
        h.add("https://b.fr", "B", now - 2 * DAY_MS);
        h.add("https://b.fr", "B2", now - DAY_MS); // même URL consécutive = mise à jour
        h.add("about:blank", "", now);
        assert_eq!(h.entries.len(), 2);
        assert_eq!(h.entries[1].title, "B2");
        h.prune(30, now);
        assert_eq!(h.entries.len(), 1);
        assert_eq!(h.search("b2", 10).len(), 1);
        h.add("https://c.fr/x", "Cé", now);
        h.clear_range(now - DAY_MS / 2, now);
        assert_eq!(h.entries.len(), 1);
    }

    #[test]
    fn history_session_only_never_written() {
        let dir = std::env::temp_dir().join(format!("rustngo-test-{}", now_ms()));
        let p = dir.join("history.json");
        let mut h = History::default();
        h.add("https://a.fr", "A", now_ms());
        h.save(&p, 0);
        assert!(!p.exists());
        h.dirty = true;
        h.save(&p, 7);
        assert!(p.exists());
        assert_eq!(History::load(&p, 7).entries.len(), 1);
        assert_eq!(History::load(&p, 0).entries.len(), 0);
        assert!(!p.exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn downloads_rules() {
        let now = 50 * DAY_MS;
        let mk = |id, state, private, finished| Download {
            id,
            url: String::new(),
            path: String::new(),
            name: String::new(),
            total: 0,
            received: 0,
            state,
            private,
            keep: false,
            started: 0,
            finished,
        };
        let d = Downloads {
            items: vec![
                mk(1, DlState::Done, false, now - 10 * DAY_MS),
                mk(2, DlState::Done, false, now - DAY_MS),
                mk(3, DlState::Done, true, now),
                mk(4, DlState::Failed, false, 0),
            ],
            next_id: 5,
            dirty: false,
        };
        assert_eq!(d.cleanable(7, now), vec![1]);
        assert_eq!(d.cleanable(0, now), vec![1, 2, 3]);
        assert_eq!(d.private_to_delete(), vec![3]);
    }
}
