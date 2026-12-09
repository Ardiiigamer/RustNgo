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
    /// vidéos dans un format que la carte graphique décode (moins de processeur)
    pub light_video: bool,
    /// préparer la page suivante au survol d'un lien
    pub preload_links: bool,
    /// sous-titres des vidéos traduits en français
    pub subs_fr: bool,
    /// service de traduction : "auto" (Google puis le traducteur local), "local", "online"
    pub translator: String,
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
    /// dernière version lancée (pour l'avis « nouveautés » après une mise à jour)
    pub seen_version: String,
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
            light_video: true,
            preload_links: true,
            subs_fr: true,
            translator: "auto".into(),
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
            seen_version: String::new(),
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

// ---------------------------------------------------------------- Barre d'adresse

/// Une suggestion sous la barre d'adresse.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Sugg {
    /// « tab » onglet ouvert, « fav » favori, « hist » historique, « go » adresse tapée,
    /// « search » recherche, « cmd » commande de RustNgo
    pub kind: &'static str,
    pub title: String,
    pub url: String,
    /// onglet à afficher (kind « tab »)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab: Option<u32>,
    /// action ou panneau à ouvrir (kind « cmd »)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub act: String,
}

/// Minuscules sans accents : « Téléchargements » et « telechargements » se valent.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            'ÿ' => 'y',
            c => c,
        })
        .collect()
}

/// Adresse sans « https:// » ni « www. » : ce que l'on tape.
pub fn bare_url(url: &str) -> &str {
    let u = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
    u.strip_prefix("www.").unwrap_or(u)
}

/// Commandes de RustNgo accessibles depuis la barre (nom, action, panneau ?).
const COMMANDS: &[(&str, &str)] = &[
    ("Réglages", "panel:settings"),
    ("Historique", "panel:history"),
    ("Téléchargements", "panel:downloads"),
    ("Favoris", "panel:bookmarks"),
    ("Nettoyage et optimisation du PC", "panel:system"),
    ("Bouclier et bloqueur de pubs", "panel:shield"),
    ("Vols pas chers", "vols"),
    ("Nouveautés de RustNgo", "nouveautes"),
    ("Navigation privée", "togglePrivate"),
    ("Rouvrir l'onglet fermé", "reopenTab"),
];

/// Suggestions pour ce qui est tapé : d'abord ce que fera Entrée, puis les commandes de RustNgo,
/// les onglets ouverts, les favoris et l'historique, du plus pertinent au moins pertinent.
/// `tabs_only` : recherche dans les onglets ouverts (Ctrl+Maj+A).
pub fn omnibox(q: &str, tabs: &[(u32, String, String)], favs: &[Bookmark], hist: &History, tabs_only: bool, limit: usize) -> Vec<Sugg> {
    let q = q.trim();
    let fq = fold(q);
    let toks: Vec<&str> = fq.split_whitespace().collect();
    let mut out: Vec<Sugg> = Vec::new();
    // ce que fera Entrée sans rien choisir
    let looks_url = !q.contains(' ') && (q.contains("://") || (q.contains('.') && !q.ends_with('.')) || q.starts_with("localhost"));
    if !tabs_only && !q.is_empty() {
        out.push(if looks_url {
            Sugg { kind: "go", title: q.to_string(), url: q.to_string(), tab: None, act: String::new() }
        } else {
            Sugg { kind: "search", title: q.to_string(), url: String::new(), tab: None, act: String::new() }
        });
    }
    // commandes : chaque mot tapé commence un mot du nom (« tele » → Téléchargements)
    if !tabs_only && fq.chars().count() >= 3 {
        for (name, act) in COMMANDS {
            let words: Vec<String> = fold(name).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
            if toks.iter().all(|t| words.iter().any(|w| w.starts_with(t))) {
                out.push(Sugg { kind: "cmd", title: name.to_string(), url: String::new(), tab: None, act: act.to_string() });
            }
        }
    }
    // score d'une page : l'adresse qui commence par ce qui est tapé passe devant
    let score = |title: &str, url: &str| -> Option<i32> {
        if toks.is_empty() {
            return Some(0);
        }
        let ft = fold(title);
        let fu = url.to_lowercase();
        if !toks.iter().all(|t| ft.contains(t) || fu.contains(t)) {
            return None;
        }
        let bare = bare_url(&fu);
        Some(if bare.starts_with(fq.as_str()) {
            40
        } else if toks.iter().all(|t| ft.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(t))) {
            20
        } else if bare.split('/').next().map(|h| toks.iter().all(|t| h.contains(t))).unwrap_or(false) {
            12
        } else {
            5
        })
    };
    let mut found: Vec<(i32, Sugg)> = Vec::new();
    for (id, title, url) in tabs {
        if let Some(sc) = score(title, url) {
            found.push((sc + 14, Sugg { kind: "tab", title: title.clone(), url: url.clone(), tab: Some(*id), act: String::new() }));
        }
    }
    if !tabs_only && !toks.is_empty() {
        for b in favs {
            if let Some(sc) = score(&b.title, &b.url) {
                found.push((sc + 9, Sugg { kind: "fav", title: b.title.clone(), url: b.url.clone(), tab: None, act: String::new() }));
            }
        }
        let mut seen: std::collections::HashMap<&str, (usize, &str, u64)> = Default::default();
        for e in hist.entries.iter().rev().take(20_000) {
            let c = seen.entry(&e.url).or_insert((0, &e.title, e.ts));
            c.0 += 1;
            if c.1.is_empty() {
                c.1 = &e.title;
            }
        }
        for (url, (n, title, _)) in seen {
            if let Some(sc) = score(title, url) {
                found.push((sc + (n as i32).min(12), Sugg { kind: "hist", title: title.to_string(), url: url.to_string(), tab: None, act: String::new() }));
            }
        }
    }
    // une adresse n'apparaît qu'une fois : l'onglet ouvert d'abord, puis le favori
    let rank = |k: &str| match k {
        "tab" => 0,
        "fav" => 1,
        _ => 2,
    };
    found.sort_by(|a, b| b.0.cmp(&a.0).then(rank(a.1.kind).cmp(&rank(b.1.kind))).then(a.1.url.len().cmp(&b.1.url.len())));
    let mut urls: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (_, s) in found {
        if out.len() >= limit {
            break;
        }
        let key = bare_url(&s.url.to_lowercase()).trim_end_matches('/').to_string();
        let fresh = urls.insert(key);
        if s.kind != "tab" && !fresh {
            continue;
        }
        out.push(s);
    }
    out.truncate(limit);
    out
}

// ---------------------------------------------------------------- Reprise de lecture

/// Où en est la lecture d'une série (scans) : dernier chapitre ouvert et position dans la page.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct ReadPos {
    pub series: String,
    pub title: String,
    pub url: String,
    /// 0 = haut du chapitre, 1 = bas
    pub frac: f32,
    pub ts: u64,
}

#[derive(Serialize, Deserialize, Debug, Default)]
pub struct Reading {
    pub items: Vec<ReadPos>,
}

impl Reading {
    /// La série remonte en tête avec son dernier chapitre ; 150 séries au plus.
    pub fn update(&mut self, series: &str, title: &str, url: &str, frac: f32) {
        if series.is_empty() || !url.starts_with("http") {
            return;
        }
        self.items.retain(|r| r.series != series);
        let title: String = title.chars().take(160).collect();
        let url: String = url.chars().take(2000).collect();
        self.items.insert(0, ReadPos { series: series.chars().take(200).collect(), title, url, frac: frac.clamp(0.0, 1.0), ts: now_ms() });
        self.items.truncate(150);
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
    /// mis en pause par l'utilisateur
    #[serde(default)]
    pub paused: bool,
    /// coupé (réseau, serveur) mais reprenable là où il s'est arrêté
    #[serde(default)]
    pub resumable: bool,
    /// vitesse moyenne récente, en octets par seconde
    #[serde(default)]
    pub speed: u64,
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
    pub fn reading(&self) -> PathBuf {
        self.config.join("lecture.json")
    }
    pub fn downloads(&self) -> PathBuf {
        self.config.join("downloads.json")
    }
    pub fn session(&self) -> PathBuf {
        self.config.join("session.json")
    }
    /// Vols : clé Travelpayouts et alertes de prix (à part des réglages affichés dans les panneaux)
    pub fn vols(&self) -> PathBuf {
        self.config.join("vols.json")
    }
    /// Traduction des scans : mémoire des séries (noms, corrections, vouvoiement)
    pub fn scans(&self) -> PathBuf {
        self.config.join("scans.json")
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

    #[test]
    fn reprise_de_lecture() {
        let mut r = Reading::default();
        r.update("atsu.moe/read/3oCB", "Chapter 1", "https://atsu.moe/read/3oCB/DOnSQ3", 0.4);
        r.update("atsu.moe/read/2QgJ", "Lazy - Chapter 9", "https://atsu.moe/read/2QgJ/W1nWSN", 1.3);
        r.update("atsu.moe/read/3oCB", "Chapter 2", "https://atsu.moe/read/3oCB/S205ZP#rs=f:0.5", 0.5);
        assert_eq!(r.items.len(), 2);
        assert_eq!(r.items[0].title, "Chapter 2");
        assert_eq!(r.items[1].frac, 1.0);
        r.update("x", "t", "javascript:alert(1)", 0.1);
        assert_eq!(r.items.len(), 2);
    }

    #[test]
    fn barre_d_adresse() {
        let mut h = History::default();
        for (u, t) in [("https://www.youtube.com/", "YouTube"), ("https://www.youtube.com/", "YouTube"), ("https://atsu.moe/read/3oCB/S205ZP", "The Flawed Swordsman Becomes a Conqueror"), ("https://fr.wikipedia.org/wiki/Mâcon", "Mâcon — Wikipédia")] {
            h.entries.push(HistoryEntry { url: u.into(), title: t.into(), ts: 1 });
        }
        let favs = vec![Bookmark { url: "https://atsu.moe/".into(), title: "Atsu".into(), folder: String::new(), added: 0 }];
        let tabs = vec![(7u32, "Flawed Swordsman - Chapter 2".to_string(), "https://atsu.moe/read/3oCB/S205ZP".to_string())];
        let s = omnibox("you", &tabs, &favs, &h, false, 8);
        assert_eq!(s[0].kind, "search");
        assert_eq!(s[1].url, "https://www.youtube.com/");
        // l'onglet ouvert passe devant la même page dans l'historique, qui n'est pas répétée
        let s = omnibox("swordsman", &tabs, &favs, &h, false, 8);
        assert_eq!(s[1].kind, "tab");
        assert_eq!(s.iter().filter(|x| x.url.contains("S205ZP")).count(), 1);
        // sans accents, et commandes
        let s = omnibox("macon", &tabs, &favs, &h, false, 8);
        assert!(s.iter().any(|x| x.url.contains("wikipedia")));
        let s = omnibox("telech", &tabs, &favs, &h, false, 8);
        assert_eq!(s[1].act, "panel:downloads");
        // adresse tapée
        assert_eq!(omnibox("atsu.moe", &tabs, &favs, &h, false, 8)[0].kind, "go");
        // recherche dans les onglets : rien d'autre
        let s = omnibox("", &tabs, &favs, &h, true, 8);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].tab, Some(7));
    }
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
            paused: false,
            resumable: false,
            speed: 0,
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
