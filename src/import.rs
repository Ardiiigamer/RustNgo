//! Import des favoris et de l'historique depuis Chrome, Edge et Brave (format Chromium).

use crate::store::{Bookmark, HistoryEntry};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Navigateurs connus : (nom, dossier « User Data » relatif à %LOCALAPPDATA%).
pub const BROWSERS: &[(&str, &str)] = &[
    ("Google Chrome", r"Google\Chrome\User Data"),
    ("Microsoft Edge", r"Microsoft\Edge\User Data"),
    ("Brave", r"BraveSoftware\Brave-Browser\User Data"),
    ("Vivaldi", r"Vivaldi\User Data"),
];

/// Profils d'un navigateur (Default, Profile 1…).
pub fn profiles(user_data: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(user_data) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if (n == "Default" || n.starts_with("Profile ")) && e.path().is_dir() {
                out.push(e.path());
            }
        }
    }
    out.sort();
    out
}

/// Horodatage Chromium (microsecondes depuis 1601) → millisecondes Unix.
pub fn chrome_time_to_ms(t: i64) -> u64 {
    if t <= 0 {
        return 0;
    }
    (t / 1000 - 11_644_473_600_000).max(0) as u64
}

fn walk(node: &Value, folder: &str, out: &mut Vec<Bookmark>) {
    match node["type"].as_str() {
        Some("url") => {
            let url = node["url"].as_str().unwrap_or("");
            if url.starts_with("http") {
                let added = node["date_added"].as_str().and_then(|s| s.parse::<i64>().ok()).map(chrome_time_to_ms).unwrap_or(0);
                out.push(Bookmark {
                    url: url.to_string(),
                    title: node["name"].as_str().unwrap_or("").to_string(),
                    folder: folder.to_string(),
                    added,
                    icon: String::new(),
                });
            }
        }
        Some("folder") => {
            let name = node["name"].as_str().unwrap_or("");
            let path = if folder.is_empty() { name.to_string() } else { format!("{folder} / {name}") };
            for c in node["children"].as_array().into_iter().flatten() {
                walk(c, &path, out);
            }
        }
        _ => {}
    }
}

pub fn read_bookmarks(file: &Path) -> Result<Vec<Bookmark>, String> {
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let mut out = vec![];
    for (key, label) in [("bookmark_bar", "Barre de favoris"), ("other", "Autres favoris"), ("synced", "Favoris sur mobile")] {
        let root = &v["roots"][key];
        for c in root["children"].as_array().into_iter().flatten() {
            walk(c, label, &mut out);
        }
    }
    Ok(out)
}

/// Lit l'historique (copie du fichier pour ne pas gêner le navigateur d'origine).
pub fn read_history(file: &Path, tmp_dir: &Path, limit: usize) -> Result<Vec<HistoryEntry>, String> {
    std::fs::create_dir_all(tmp_dir).map_err(|e| e.to_string())?;
    let copy = tmp_dir.join("history-import.sqlite");
    std::fs::copy(file, &copy).map_err(|_| "fichier d'historique verrouillé : ferme le navigateur et réessaie".to_string())?;
    let result = (|| {
        let db = rusqlite::Connection::open_with_flags(&copy, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
        let mut stmt = db
            .prepare(
                "SELECT u.url, u.title, v.visit_time FROM visits v JOIN urls u ON u.id = v.url \
                 WHERE u.url LIKE 'http%' ORDER BY v.visit_time DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([limit as i64], |r| {
                Ok(HistoryEntry { url: r.get::<_, String>(0)?, title: r.get::<_, String>(1).unwrap_or_default(), ts: chrome_time_to_ms(r.get::<_, i64>(2)?) })
            })
            .map_err(|e| e.to_string())?;
        let mut out: Vec<HistoryEntry> = rows.filter_map(Result::ok).collect();
        out.reverse();
        Ok(out)
    })();
    let _ = std::fs::remove_file(&copy);
    result
}

#[derive(Default, Debug)]
pub struct Imported {
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<HistoryEntry>,
    pub sources: Vec<String>,
    pub errors: Vec<String>,
}

/// Importe tout ce qui est trouvé pour le navigateur `name` (tous ses profils).
pub fn import_browser(local_appdata: &Path, name: &str, tmp_dir: &Path, history_limit: usize) -> Imported {
    let mut res = Imported::default();
    let Some((_, rel)) = BROWSERS.iter().find(|(n, _)| *n == name) else {
        res.errors.push(format!("{name} : navigateur inconnu"));
        return res;
    };
    let user_data = local_appdata.join(rel.replace('\\', std::path::MAIN_SEPARATOR_STR));
    let profs = profiles(&user_data);
    if profs.is_empty() {
        res.errors.push(format!("{name} n'est pas installé (aucun profil trouvé)."));
        return res;
    }
    for p in profs {
        let pname = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let bm = p.join("Bookmarks");
        if bm.exists() {
            match read_bookmarks(&bm) {
                Ok(b) => res.bookmarks.extend(b),
                Err(e) => res.errors.push(format!("{name} ({pname}), favoris : {e}")),
            }
        }
        let hist = p.join("History");
        if hist.exists() {
            match read_history(&hist, tmp_dir, history_limit) {
                Ok(h) => res.history.extend(h),
                Err(e) => res.errors.push(format!("{name} ({pname}), historique : {e}")),
            }
        }
        res.sources.push(format!("{name} ({pname})"));
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_fake_chrome_profile() {
        let root = std::env::temp_dir().join(format!("rustngo-import-{}", crate::util::now_ms()));
        let prof = root.join("Google").join("Chrome").join("User Data").join("Default");
        std::fs::create_dir_all(&prof).unwrap();
        // 13_400_000_000_000_000 µs depuis 1601 ≈ 2025
        let bookmarks = r#"{"roots":{
          "bookmark_bar":{"children":[{"type":"url","name":"YouTube","url":"https://www.youtube.com/","date_added":"13400000000000000"},
            {"type":"folder","name":"Jeux","children":[{"type":"url","name":"Steam","url":"https://store.steampowered.com/"}]}]},
          "other":{"children":[{"type":"url","name":"JS","url":"javascript:alert(1)"}]},
          "synced":{"children":[]}}}"#;
        std::fs::write(prof.join("Bookmarks"), bookmarks).unwrap();
        let db = rusqlite::Connection::open(prof.join("History")).unwrap();
        db.execute_batch(
            "CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_time INTEGER);
             CREATE TABLE visits(id INTEGER PRIMARY KEY, url INTEGER, visit_time INTEGER);
             INSERT INTO urls VALUES (1,'https://www.lemonde.fr/','Le Monde',2,13400000000000000),(2,'file:///C:/x.pdf','x',1,13400000000000000);
             INSERT INTO visits VALUES (1,1,13400000000000000),(2,1,13400000100000000),(3,2,13400000000000000);",
        )
        .unwrap();
        drop(db);
        let r = import_browser(&root, "Google Chrome", &root.join("tmp"), 1000);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(r.bookmarks.len(), 2);
        assert_eq!(r.bookmarks[1].folder, "Barre de favoris / Jeux");
        assert!(r.bookmarks[0].added > 1_700_000_000_000);
        assert_eq!(r.history.len(), 2);
        assert!(r.history[0].ts < r.history[1].ts);
        assert!(import_browser(&root, "Brave", &root.join("tmp"), 10).errors[0].contains("pas installé"));

        let mut bm = crate::store::Bookmarks::default();
        assert_eq!(bm.merge(r.bookmarks.clone()), 2);
        assert_eq!(bm.merge(r.bookmarks), 0, "pas de doublons");
        let mut h = crate::store::History::default();
        assert_eq!(h.merge(r.history.clone(), -1, crate::util::now_ms()), 2);
        assert_eq!(h.merge(r.history, -1, crate::util::now_ms()), 0);
        let _ = std::fs::remove_dir_all(root);
    }
}
