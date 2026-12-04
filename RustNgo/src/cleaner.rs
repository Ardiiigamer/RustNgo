//! Nettoyage de fichiers inutiles (façon CCleaner), prudent :
//! - ne suit jamais les liens symboliques / jonctions ;
//! - ignore les fichiers récents ou verrouillés (en cours d'utilisation) ;
//! - ne touche qu'à des dossiers de cache / temporaires connus.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug)]
pub struct Target {
    pub dir: PathBuf,
    /// Si défini, ne traite que les fichiers du premier niveau commençant par ce préfixe.
    pub prefix: Option<String>,
    pub min_age: Duration,
}

#[derive(Clone, Debug)]
pub struct Category {
    pub id: &'static str,
    pub label: &'static str,
    pub desc: &'static str,
    pub admin: bool,
    pub default_on: bool,
    /// Catégorie gérée à part par l'application (ex. Corbeille).
    pub special: bool,
    pub targets: Vec<Target>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Stats {
    pub bytes: u64,
    pub files: u64,
    pub skipped: u64,
}

impl Stats {
    pub fn add(&mut self, o: &Stats) {
        self.bytes += o.bytes;
        self.files += o.files;
        self.skipped += o.skipped;
    }
}

const H: u64 = 3600;

fn t(dir: impl Into<PathBuf>, hours: u64) -> Target {
    Target { dir: dir.into(), prefix: None, min_age: Duration::from_secs(hours * H) }
}

fn chromium_caches(user_data: &Path, out: &mut Vec<Target>) {
    let Ok(rd) = fs::read_dir(user_data) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name == "Default" || name.starts_with("Profile ") || name == "Guest Profile" {
            for sub in ["Cache", "Code Cache", "GPUCache"] {
                out.push(t(e.path().join(sub), 0));
            }
        }
    }
    for sub in ["ShaderCache", "GrShaderCache", "GraphiteDawnCache"] {
        out.push(t(user_data.join(sub), 0));
    }
}

/// Liste des catégories, à partir des variables d'environnement Windows.
pub fn categories(env: &dyn Fn(&str) -> Option<String>) -> Vec<Category> {
    let p = |var: &str| env(var).map(PathBuf::from);
    let mut cats = vec![];

    if let Some(temp) = p("TEMP") {
        cats.push(Category {
            id: "user_temp",
            label: "Fichiers temporaires (ton compte)",
            desc: "Dossier %TEMP%. Les fichiers de moins de 24 h et ceux en cours d'utilisation sont conservés.",
            admin: false,
            default_on: true,
            special: false,
            targets: vec![t(temp, 24)],
        });
    }
    cats.push(Category {
        id: "recycle",
        label: "Corbeille",
        desc: "Vide la corbeille de tous les lecteurs.",
        admin: false,
        default_on: true,
        special: true,
        targets: vec![],
    });
    if let Some(local) = p("LOCALAPPDATA") {
        cats.push(Category {
            id: "user_reports",
            label: "Rapports d'erreurs (ton compte)",
            desc: "Vidages mémoire et rapports d'erreurs des applications plantées.",
            admin: false,
            default_on: true,
            special: false,
            targets: vec![t(local.join("CrashDumps"), 0), t(local.join(r"Microsoft\Windows\WER"), 0)],
        });
        cats.push(Category {
            id: "thumbs",
            label: "Cache des miniatures",
            desc: "Aperçus d'images de l'Explorateur, recréés automatiquement. Une partie peut être verrouillée par l'Explorateur.",
            admin: false,
            default_on: true,
            special: false,
            targets: vec![Target {
                dir: local.join(r"Microsoft\Windows\Explorer"),
                prefix: Some("thumbcache_".into()),
                min_age: Duration::ZERO,
            }],
        });
        let mut browser_targets = vec![];
        for base in [
            r"Google\Chrome\User Data",
            r"Microsoft\Edge\User Data",
            r"BraveSoftware\Brave-Browser\User Data",
            r"Vivaldi\User Data",
        ] {
            chromium_caches(&local.join(base), &mut browser_targets);
        }
        if let Some(roaming) = p("APPDATA") {
            for opera in [r"Opera Software\Opera Stable", r"Opera Software\Opera GX Stable"] {
                for sub in ["Cache", "Code Cache", "GPUCache"] {
                    browser_targets.push(t(local.join(opera).join(sub), 0));
                    browser_targets.push(t(roaming.join(opera).join(sub), 0));
                }
            }
        }
        if let Ok(rd) = fs::read_dir(local.join(r"Mozilla\Firefox\Profiles")) {
            for e in rd.flatten() {
                browser_targets.push(t(e.path().join("cache2"), 0));
            }
        }
        cats.push(Category {
            id: "browsers",
            label: "Cache des autres navigateurs",
            desc: "Chrome, Edge, Brave, Vivaldi, Opera, Firefox (cache uniquement : ni mots de passe, ni historique, ni cookies). Ferme-les avant.",
            admin: false,
            default_on: false,
            special: false,
            targets: browser_targets,
        });
        cats.push(Category {
            id: "shaders",
            label: "Cache des shaders (DirectX, NVIDIA, AMD)",
            desc: "Se reconstruit tout seul, mais les jeux peuvent saccader un peu au premier lancement.",
            admin: false,
            default_on: false,
            special: false,
            targets: vec![
                t(local.join("D3DSCache"), 0),
                t(local.join(r"NVIDIA\DXCache"), 0),
                t(local.join(r"NVIDIA\GLCache"), 0),
                t(local.join(r"AMD\DxCache"), 0),
                t(local.join(r"AMD\DxcCache"), 0),
                t(local.join(r"AMD\VkCache"), 0),
            ],
        });
    }
    if let Some(win) = p("SystemRoot") {
        cats.push(Category {
            id: "win_temp",
            label: "Fichiers temporaires de Windows",
            desc: "Dossier Windows\\Temp (fichiers de plus de 24 h). Droits administrateur.",
            admin: true,
            default_on: true,
            special: false,
            targets: vec![t(win.join("Temp"), 24)],
        });
        cats.push(Category {
            id: "wu_cache",
            label: "Cache de Windows Update",
            desc: "Mises à jour déjà téléchargées et installées. Droits administrateur.",
            admin: true,
            default_on: true,
            special: false,
            targets: vec![t(win.join(r"SoftwareDistribution\Download"), 24)],
        });
        let mut sys_reports = vec![
            t(win.join("Minidump"), 0),
            Target { dir: win.clone(), prefix: Some("MEMORY.DMP".into()), min_age: Duration::ZERO },
        ];
        if let Some(pd) = p("ProgramData") {
            for sub in ["ReportArchive", "ReportQueue", "Temp"] {
                sys_reports.push(t(pd.join(r"Microsoft\Windows\WER").join(sub), 0));
            }
        }
        cats.push(Category {
            id: "sys_reports",
            label: "Rapports d'erreurs et vidages mémoire (système)",
            desc: "Utiles seulement pour diagnostiquer un écran bleu. Droits administrateur.",
            admin: true,
            default_on: true,
            special: false,
            targets: sys_reports,
        });
        cats.push(Category {
            id: "win_logs",
            label: "Anciens journaux de Windows",
            desc: "Journaux d'installation (CBS, DISM) de plus de 7 jours. Droits administrateur.",
            admin: true,
            default_on: false,
            special: false,
            targets: vec![t(win.join(r"Logs\CBS"), 24 * 7), t(win.join(r"Logs\DISM"), 24 * 7)],
        });
    }
    cats
}

fn old_enough(meta: &fs::Metadata, min_age: Duration) -> bool {
    if min_age.is_zero() {
        return true;
    }
    let newest = [meta.modified().ok(), meta.created().ok()].into_iter().flatten().max();
    match newest.and_then(|m| SystemTime::now().duration_since(m).ok()) {
        Some(age) => age >= min_age,
        None => false,
    }
}

/// Parcourt `dir`. En mode suppression, efface ce qui peut l'être.
/// Renvoie vrai si le dossier est vide à la fin.
fn walk(dir: &Path, target: &Target, delete: bool, depth: u32, st: &mut Stats) -> bool {
    let Ok(rd) = fs::read_dir(dir) else {
        return false;
    };
    let mut empty = true;
    for entry in rd.flatten() {
        let path = entry.path();
        if depth == 0 {
            if let Some(prefix) = &target.prefix {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if !name.starts_with(&prefix.to_lowercase()) {
                    empty = false;
                    continue;
                }
            }
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            empty = false;
            continue;
        };
        let ft = meta.file_type();
        if ft.is_symlink() {
            // Jamais de lien ni de jonction : on pourrait sortir du dossier visé.
            empty = false;
            continue;
        }
        if ft.is_dir() {
            if depth >= 40 || target.prefix.is_some() {
                empty = false;
                continue;
            }
            let sub_empty = walk(&path, target, delete, depth + 1, st);
            if !(delete && sub_empty && old_enough(&meta, target.min_age) && fs::remove_dir(&path).is_ok()) {
                empty = false;
            }
            continue;
        }
        if !old_enough(&meta, target.min_age) {
            empty = false;
            continue;
        }
        let len = meta.len();
        if !delete {
            st.bytes += len;
            st.files += 1;
            empty = false;
            continue;
        }
        let mut removed = fs::remove_file(&path).is_ok();
        if !removed && meta.permissions().readonly() {
            let mut perm = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
            if fs::set_permissions(&path, perm).is_ok() {
                removed = fs::remove_file(&path).is_ok();
            }
        }
        if removed {
            st.bytes += len;
            st.files += 1;
        } else {
            st.skipped += 1;
            empty = false;
        }
    }
    empty
}

pub fn scan(cat: &Category) -> Stats {
    let mut st = Stats::default();
    for target in &cat.targets {
        walk(&target.dir, target, false, 0, &mut st);
    }
    st
}

pub fn clean(cat: &Category) -> Stats {
    let mut st = Stats::default();
    for target in &cat.targets {
        // On ne supprime jamais le dossier visé lui-même, seulement son contenu.
        walk(&target.dir, target, true, 0, &mut st);
    }
    st
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_old_files_only_and_never_follows_links() {
        let root = std::env::temp_dir().join(format!("rustngo-clean-{}", crate::util::now_ms()));
        let temp = root.join("temp");
        let outside = root.join("precieux");
        fs::create_dir_all(temp.join("sous/dossier")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(temp.join("a.tmp"), vec![0u8; 1000]).unwrap();
        fs::write(temp.join("sous/dossier/b.tmp"), vec![0u8; 500]).unwrap();
        fs::write(outside.join("photo.jpg"), b"ne pas toucher").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, temp.join("lien")).unwrap();

        let cat = Category {
            id: "t",
            label: "",
            desc: "",
            admin: false,
            default_on: true,
            special: false,
            targets: vec![t(&temp, 0)],
        };
        let s = scan(&cat);
        assert_eq!((s.files, s.bytes), (2, 1500));
        let c = clean(&cat);
        assert_eq!((c.files, c.bytes), (2, 1500));
        assert!(temp.exists(), "le dossier visé reste");
        assert!(!temp.join("sous").exists(), "sous-dossiers vides supprimés");
        assert!(outside.join("photo.jpg").exists(), "rien hors du dossier");

        // Fichiers récents protégés
        fs::write(temp.join("recent.tmp"), b"x").unwrap();
        let recent = Category { targets: vec![t(&temp, 24)], ..cat.clone() };
        assert_eq!(clean(&recent).files, 0);
        assert!(temp.join("recent.tmp").exists());

        // Préfixe
        fs::write(temp.join("thumbcache_32.db"), b"x").unwrap();
        let pref = Category {
            targets: vec![Target { dir: temp.clone(), prefix: Some("thumbcache_".into()), min_age: Duration::ZERO }],
            ..cat
        };
        assert_eq!(clean(&pref).files, 1);
        assert!(temp.join("recent.tmp").exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn categories_from_env() {
        let env = |k: &str| match k {
            "TEMP" => Some("/tmp/x".to_string()),
            "SystemRoot" => Some("C:/Windows".to_string()),
            _ => None,
        };
        let cats = categories(&env);
        let ids: Vec<_> = cats.iter().map(|c| c.id).collect();
        assert!(ids.contains(&"user_temp") && ids.contains(&"wu_cache") && ids.contains(&"recycle"));
        assert!(cats.iter().find(|c| c.id == "wu_cache").unwrap().admin);
    }
}
