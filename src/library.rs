//! Bibliothèque de scans : séries suivies, dernier chapitre lu, nouveaux chapitres trouvés.
//! Les numéros de chapitre sont lus dans le texte des liens (« Chapter 120 », « Chapitre 12.5 »,
//! « Ep. 30 ») ou dans leur adresse (« /chapter-120 »).

use crate::util::now_ms;
use serde::{Deserialize, Serialize};

/// Vérification des séries suivies : toutes les 6 heures au plus.
pub const CHECK_EVERY_MS: u64 = 6 * 3600 * 1000;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Followed {
    /// clé de la série (même calcul que la traduction des scans : site + chemin sans le chapitre)
    pub series: String,
    pub name: String,
    /// page de la série (liste des chapitres)
    pub series_url: String,
    pub cover: String,
    pub added: u64,
    /// dernier chapitre lu (numéro, adresse, moment)
    pub read_num: f64,
    pub read_url: String,
    pub read_ts: u64,
    /// dernier chapitre paru connu
    pub latest_num: f64,
    pub latest_url: String,
    /// chapitres connus (numéro → adresse), pour ouvrir le suivant non lu
    pub chapters: Vec<(f64, String)>,
    pub checked: u64,
    /// problème à la dernière vérification (page introuvable, aucun chapitre lu…)
    pub problem: String,
}

impl Followed {
    /// Chapitres parus et pas encore lus.
    pub fn unread(&self) -> usize {
        if self.latest_num <= self.read_num {
            return 0;
        }
        let n = self.chapters.iter().filter(|(n, _)| *n > self.read_num).count();
        // liste des chapitres incomplète : au moins l'écart entre le dernier lu et le dernier paru
        n.max(if self.chapters.is_empty() { (self.latest_num - self.read_num).ceil().max(1.0) as usize } else { 0 })
    }

    /// Chapitre à ouvrir pour continuer : le premier paru après le dernier lu, sinon le dernier lu.
    pub fn next_url(&self) -> String {
        self.chapters
            .iter()
            .filter(|(n, _)| *n > self.read_num)
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(_, u)| u.clone())
            .unwrap_or_else(|| if self.read_url.is_empty() { self.series_url.clone() } else { self.read_url.clone() })
    }
}

#[derive(Serialize, Deserialize, Debug, Default)]
pub struct Library {
    pub items: Vec<Followed>,
}

/// Ce que la page d'un chapitre dit d'elle-même (envoyé par le script de la page).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ChapterInfo {
    pub series: String,
    pub name: String,
    pub num: f64,
    pub url: String,
    pub series_url: String,
    pub cover: String,
    pub next: String,
    pub prev: String,
}

impl Library {
    pub fn get(&self, series: &str) -> Option<&Followed> {
        self.items.iter().find(|f| f.series == series)
    }

    pub fn is_followed(&self, series: &str) -> bool {
        !series.is_empty() && self.items.iter().any(|f| f.series == series)
    }

    /// Suivre la série du chapitre affiché.
    pub fn follow(&mut self, c: &ChapterInfo) {
        if c.series.is_empty() || self.is_followed(&c.series) || self.items.len() >= 300 {
            return;
        }
        let now = now_ms();
        self.items.insert(
            0,
            Followed {
                series: c.series.clone(),
                name: clip(&c.name, 120),
                series_url: c.series_url.clone(),
                cover: c.cover.clone(),
                added: now,
                read_num: c.num,
                read_url: c.url.clone(),
                read_ts: now,
                latest_num: c.num,
                latest_url: c.url.clone(),
                chapters: if c.num > 0.0 { vec![(c.num, c.url.clone())] } else { Vec::new() },
                checked: 0,
                problem: String::new(),
            },
        );
    }

    pub fn unfollow(&mut self, series: &str) {
        self.items.retain(|f| f.series != series);
    }

    /// Un chapitre d'une série suivie vient d'être ouvert : il devient le dernier lu s'il est plus loin.
    /// Vrai si quelque chose a changé.
    pub fn on_read(&mut self, c: &ChapterInfo) -> bool {
        let Some(f) = self.items.iter_mut().find(|f| f.series == c.series) else { return false };
        let mut changed = false;
        if c.num >= f.read_num || f.read_url.is_empty() {
            if c.num != f.read_num || f.read_url != c.url {
                changed = true;
            }
            f.read_num = c.num;
            f.read_url = c.url.clone();
            f.read_ts = now_ms();
        }
        if c.num > f.latest_num {
            f.latest_num = c.num;
            f.latest_url = c.url.clone();
            changed = true;
        }
        if c.num > 0.0 && !f.chapters.iter().any(|(n, _)| *n == c.num) {
            f.chapters.push((c.num, c.url.clone()));
            sort_chapters(&mut f.chapters);
            changed = true;
        }
        if f.series_url.is_empty() && !c.series_url.is_empty() {
            f.series_url = c.series_url.clone();
        }
        if f.cover.is_empty() && !c.cover.is_empty() {
            f.cover = c.cover.clone();
        }
        changed
    }

    /// Séries à vérifier maintenant (jamais vérifiées, ou pas depuis 6 heures).
    pub fn due(&self, now: u64) -> Vec<String> {
        self.items
            .iter()
            .filter(|f| f.series_url.starts_with("http") && now.saturating_sub(f.checked) >= CHECK_EVERY_MS)
            .map(|f| f.series.clone())
            .collect()
    }

    /// Résultat de la vérification d'une série : liens (adresse, texte) trouvés sur sa page.
    /// Renvoie les nouveaux chapitres parus depuis la vérification précédente (numéro, adresse).
    pub fn apply_check(&mut self, series: &str, links: &[(String, String)], now: u64) -> Vec<(f64, String)> {
        let Some(f) = self.items.iter_mut().find(|f| f.series == series) else { return Vec::new() };
        // première vérification : ce qui est déjà paru n'est pas annoncé comme nouveau (juste non lu)
        let first = f.checked == 0;
        f.checked = now;
        let host = crate::util::host_of(&f.series_url);
        let found = chapter_links(links, &host, &f.read_url);
        if found.is_empty() {
            f.problem = "Aucun chapitre trouvé sur la page de la série".into();
            return Vec::new();
        }
        f.problem.clear();
        let before = f.latest_num;
        let mut fresh = Vec::new();
        for (n, u) in found {
            if !f.chapters.iter().any(|(k, _)| *k == n) {
                if n > before && !first {
                    fresh.push((n, u.clone()));
                }
                f.chapters.push((n, u));
            }
        }
        sort_chapters(&mut f.chapters);
        // au plus 2000 chapitres gardés (les plus récents)
        if f.chapters.len() > 2000 {
            let cut = f.chapters.len() - 2000;
            f.chapters.drain(..cut);
        }
        if let Some((n, u)) = f.chapters.last().cloned() {
            if n > f.latest_num {
                f.latest_num = n;
                f.latest_url = u;
            }
        }
        fresh.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        fresh
    }

    /// Nombre total de chapitres non lus (pour le badge de la barre).
    pub fn unread_total(&self) -> usize {
        self.items.iter().map(|f| f.unread()).sum()
    }
}

fn sort_chapters(v: &mut Vec<(f64, String)>) {
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    v.dedup_by(|a, b| a.0 == b.0);
}

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Numéro de chapitre lu dans un texte de lien ou un titre : « Chapter 120 », « Chapitre 12.5 »,
/// « Ch. 7 », « Episode 30 », « Ép. 4 », « #45 ».
pub fn chapter_num_text(t: &str) -> Option<f64> {
    let re = regex_lite();
    re.0.captures(t).and_then(|c| c.get(1)).and_then(|m| m.as_str().replace(',', ".").parse::<f64>().ok()).filter(|n| *n >= 0.0 && *n < 100_000.0)
}

/// Numéro de chapitre lu dans une adresse : « /chapter-120 », « /chapitre/12-5 », « -ch-7 », « /episode-30 ».
pub fn chapter_num_url(u: &str) -> Option<f64> {
    let re = regex_lite();
    let path = u.split(['?', '#']).next().unwrap_or(u);
    re.1.captures(path)
        .and_then(|c| {
            let a = c.get(1)?.as_str();
            let b = c.get(2).map(|m| m.as_str());
            Some(match b {
                Some(b) => format!("{a}.{b}"),
                None => a.to_string(),
            })
        })
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|n| *n >= 0.0 && *n < 100_000.0)
}

fn regex_lite() -> &'static (regex::Regex, regex::Regex) {
    static RE: std::sync::OnceLock<(regex::Regex, regex::Regex)> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        (
            regex::Regex::new(r"(?i)(?:\bchap(?:ter|itre)?\b\.?|\bch\.?|\bc\.|\bepisode\b|\bépisode\b|\bép\.?|\bep\b\.?|#)\s*[-:]?\s*(\d+(?:[.,]\d+)?)").expect("re"),
            regex::Regex::new(r"(?i)(?:chapter|chapitre|chap|ch|episode|ep|capitulo)[-_/.]?(\d+)(?:[-_.](\d{1,2})\b)?").expect("re"),
        )
    })
}

/// Liens de chapitres d'une page de série : même site, numéro lisible. Les liens dont le texte
/// annonce un chapitre comptent d'abord ; sinon, ceux dont l'adresse ressemble à celle du chapitre lu.
pub fn chapter_links(links: &[(String, String)], host: &str, read_url: &str) -> Vec<(f64, String)> {
    let same_site = |u: &str| {
        let h = crate::util::host_of(u);
        !h.is_empty() && (h == host || h.ends_with(&format!(".{host}")) || host.ends_with(&format!(".{h}")))
    };
    // dossier des chapitres : « https://site/read/3oCB/ » pour « https://site/read/3oCB/S205ZP »
    let read_dir = read_url.rsplit_once('/').map(|(d, _)| format!("{d}/")).unwrap_or_default();
    let mut out: Vec<(f64, String)> = Vec::new();
    for (u, t) in links.iter().take(5000) {
        if !u.starts_with("http") || !same_site(u) {
            continue;
        }
        let lower = t.to_lowercase();
        // « premier chapitre », « dernier chapitre », « suivant » : doublons, pas des chapitres à part
        if ["next", "prev", "suivant", "précédent", "first", "last", "premier", "dernier"].iter().any(|w| lower.starts_with(w)) {
            continue;
        }
        let n = chapter_num_text(t).or_else(|| chapter_num_url(u)).or_else(|| {
            // même dossier que le chapitre lu (lecteurs « /read/série/id ») : numéro seul dans le texte
            if !read_dir.is_empty() && u.starts_with(&read_dir) {
                t.trim().split_whitespace().next().and_then(|w| w.parse::<f64>().ok())
            } else {
                None
            }
        });
        if let Some(n) = n {
            if !out.iter().any(|(k, _)| *k == n) {
                out.push((n, u.clone()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeros_de_chapitre() {
        assert_eq!(chapter_num_text("Solo Leveling - Chapter 120"), Some(120.0));
        assert_eq!(chapter_num_text("Chapitre 12,5"), Some(12.5));
        assert_eq!(chapter_num_text("Ch. 7 : Le retour"), Some(7.0));
        assert_eq!(chapter_num_text("Épisode 30"), Some(30.0));
        assert_eq!(chapter_num_text("Volume 3"), None);
        assert_eq!(chapter_num_url("https://x.com/series/abc/chapter-120/"), Some(120.0));
        assert_eq!(chapter_num_url("https://x.com/manga/abc-chapitre-12-5"), Some(12.5));
        assert_eq!(chapter_num_url("https://x.com/read/3oCB/S205ZP"), None);
    }

    fn chap(n: f64, url: &str) -> ChapterInfo {
        ChapterInfo { series: "x.com/series/abc".into(), name: "Abc".into(), num: n, url: url.into(), series_url: "https://x.com/series/abc".into(), ..Default::default() }
    }

    #[test]
    fn suivre_lire_et_nouveaux_chapitres() {
        let mut lib = Library::default();
        lib.follow(&chap(10.0, "https://x.com/series/abc/chapter-10"));
        assert!(lib.is_followed("x.com/series/abc"));
        assert_eq!(lib.unread_total(), 0);
        // première vérification : les chapitres déjà parus ne sont pas annoncés, mais comptent comme non lus
        let links: Vec<(String, String)> = (1..=12).map(|n| (format!("https://x.com/series/abc/chapter-{n}"), format!("Chapter {n}"))).chain([("https://autre.com/chapter-99".to_string(), "Chapter 99".to_string()), ("https://x.com/series/abc/chapter-12".to_string(), "Dernier chapitre".to_string())]).collect();
        assert!(lib.apply_check("x.com/series/abc", &links, 1).is_empty());
        let f = lib.get("x.com/series/abc").unwrap();
        assert_eq!(f.latest_num, 12.0);
        assert_eq!(f.unread(), 2);
        assert_eq!(f.next_url(), "https://x.com/series/abc/chapter-11");
        // vérification suivante : le chapitre 13 vient de paraître
        let mut more = links.clone();
        more.push(("https://x.com/series/abc/chapter-13".to_string(), "Chapter 13".to_string()));
        let fresh = lib.apply_check("x.com/series/abc", &more, 2);
        assert_eq!(fresh.iter().map(|f| f.0).collect::<Vec<_>>(), vec![13.0]);
        assert!(lib.apply_check("x.com/series/abc", &more, 2).is_empty());
        // lire le 11 : il reste le 12
        assert!(lib.on_read(&chap(11.0, "https://x.com/series/abc/chapter-11")));
        assert_eq!(lib.unread_total(), 2);
        // relire un ancien chapitre ne recule pas la lecture
        lib.on_read(&chap(3.0, "https://x.com/series/abc/chapter-3"));
        assert_eq!(lib.get("x.com/series/abc").unwrap().read_num, 11.0);
        // à vérifier de nouveau 6 h après
        assert!(lib.due(2 + CHECK_EVERY_MS).contains(&"x.com/series/abc".to_string()));
        assert!(lib.due(3).is_empty());
        lib.unfollow("x.com/series/abc");
        assert!(lib.items.is_empty());
    }

    #[test]
    fn lecteur_sans_numero_dans_l_adresse() {
        // atsu.moe : /read/<série>/<id>, le numéro n'est que dans le texte du lien
        let links = vec![
            ("https://atsu.moe/read/3oCB/S205ZP".to_string(), "Chapter 2".to_string()),
            ("https://atsu.moe/read/3oCB/DOnSQ3".to_string(), "Chapter 1".to_string()),
            ("https://atsu.moe/read/3oCB/ZZ9".to_string(), "3".to_string()),
        ];
        let v = chapter_links(&links, "atsu.moe", "https://atsu.moe/read/3oCB/DOnSQ3");
        assert_eq!(v.len(), 3);
        assert!(v.contains(&(3.0, "https://atsu.moe/read/3oCB/ZZ9".to_string())));
    }
}
