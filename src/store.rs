//! Réglages, historique, téléchargements et session, stockés en JSON.

use crate::util::now_ms;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const DAY_MS: u64 = 86_400_000;

/// Fichiers abîmés retrouvés au chargement : un message par fichier, que l'application affiche.
static REPAIRS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Messages des fichiers réparés depuis le dernier appel (vidés).
pub fn take_repairs() -> Vec<String> {
    REPAIRS.lock().map(|mut r| std::mem::take(&mut *r)).unwrap_or_default()
}

/// Copie de secours : la version précédente du fichier, gardée à chaque enregistrement.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".bak");
    PathBuf::from(p)
}

/// Nom du fichier pour l'utilisateur (« Réglages », « Favoris »…).
fn file_label(path: &Path) -> String {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    match name {
        "settings.json" => "Réglages",
        "history.json" => "Historique",
        "bookmarks.json" => "Favoris",
        "session.json" => "Onglets de la dernière session",
        "lecture.json" => "Lectures en cours",
        "bibliotheque.json" => "Bibliothèque de scans",
        "extensions.json" => "Extensions",
        "downloads.json" => "Téléchargements",
        "vols.json" => "Vols suivis",
        _ => return name.to_string(),
    }
    .to_string()
}

/// Lecture d'un fichier JSON sans jamais tout perdre en silence :
/// - fichier absent : la copie de secours s'il y en a une (coupure pendant un enregistrement), sinon les valeurs par défaut ;
/// - un champ illisible : seul ce champ revient à sa valeur par défaut (et seules les lignes illisibles d'une liste sont écartées) ;
/// - fichier coupé ou illisible : la copie de secours, sinon les valeurs par défaut.
/// Un fichier abîmé est gardé à côté (« .abime-… ») et un message est préparé pour l'utilisateur.
pub fn load_json<T: DeserializeOwned + Serialize + Default>(path: &Path) -> T {
    let (v, msg) = load_json_report(path);
    if let Some(m) = msg {
        if let Ok(mut r) = REPAIRS.lock() {
            r.push(m);
        }
    }
    v
}

/// Comme `load_json`, en rendant le message au lieu de le garder.
pub fn load_json_report<T: DeserializeOwned + Serialize + Default>(path: &Path) -> (T, Option<String>) {
    use crate::i18n::{tr, trf};
    let label = tr(&file_label(path));
    let bak = backup_path(path);
    let text = match fs::read(path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(_) => {
            // pas de fichier : peut-être une coupure entre deux étapes d'un enregistrement
            return match read_whole::<T>(&bak) {
                Some(v) => (v, Some(trf("{} : fichier introuvable, la copie de secours a été reprise.", &[&label]))),
                None => (T::default(), None),
            };
        }
    };
    let text = text.trim_start_matches('\u{feff}');
    if let Ok(v) = serde_json::from_str::<T>(text) {
        return (v, None);
    }
    let aside = set_aside(path);
    let kept = aside.as_ref().map(|p| p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string()).unwrap_or_default();
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(value) => {
            let (v, lost) = recover::<T>(value);
            let what = if lost.is_empty() { tr("quelques éléments") } else { lost.join(", ") };
            (v, Some(trf("{} : une partie du fichier était illisible ({}), remise par défaut. Le reste est conservé. Ancien fichier gardé : {}", &[&label, &what, &kept])))
        }
        Err(_) => match read_whole::<T>(&bak) {
            Some(v) => (v, Some(trf("{} : le fichier était coupé ou illisible, la version précédente a été reprise. Ancien fichier gardé : {}", &[&label, &kept]))),
            None => (T::default(), Some(trf("{} : le fichier était illisible et sans copie de secours, valeurs par défaut. Ancien fichier gardé : {}", &[&label, &kept]))),
        },
    }
}

/// Lit un fichier entièrement valide (ou récupérable champ par champ), sinon rien.
fn read_whole<T: DeserializeOwned + Serialize + Default>(path: &Path) -> Option<T> {
    let text = fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    Some(recover::<T>(value).0)
}

/// Met de côté un fichier abîmé (jamais écrasé ensuite) : « nom.abime-<date>.json ».
fn set_aside(path: &Path) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_str()?;
    let to = path.with_file_name(format!("{stem}.abime-{}.json", now_ms() / 1000));
    fs::copy(path, &to).ok()?;
    Some(to)
}

/// Récupération champ par champ : chaque champ (ou chaque ligne d'une liste) lisible est gardé,
/// le reste prend sa valeur par défaut. Rend aussi les noms des champs perdus.
fn recover<T: DeserializeOwned + Serialize + Default>(value: serde_json::Value) -> (T, Vec<String>) {
    use serde_json::Value;
    let ok = |v: &Value| serde_json::from_value::<T>(v.clone()).is_ok();
    let mut lost = Vec::new();
    let base = serde_json::to_value(T::default()).unwrap_or(Value::Null);
    let fixed = match (value, base) {
        // une liste : on garde chaque ligne lisible
        (Value::Array(items), Value::Array(_)) => {
            let n = items.len();
            let kept: Vec<Value> = items.into_iter().filter(|e| ok(&Value::Array(vec![e.clone()]))).collect();
            if kept.len() < n {
                lost.push(crate::i18n::trf("{} ligne(s)", &[&(n - kept.len()).to_string()]));
            }
            Value::Array(kept)
        }
        // un objet : on garde chaque champ lisible (et, pour un champ liste, chaque ligne lisible)
        (Value::Object(fields), Value::Object(base)) => {
            let mut cur = Value::Object(base);
            for (k, v) in fields {
                let mut trial = cur.clone();
                trial[&k] = v.clone();
                if ok(&trial) {
                    cur = trial;
                    continue;
                }
                if let Value::Array(items) = v {
                    let n = items.len();
                    let kept: Vec<Value> = items
                        .into_iter()
                        .filter(|e| {
                            let mut one = cur.clone();
                            one[&k] = Value::Array(vec![e.clone()]);
                            ok(&one)
                        })
                        .collect();
                    let mut trial = cur.clone();
                    let k_kept = kept.len();
                    trial[&k] = Value::Array(kept);
                    if ok(&trial) {
                        cur = trial;
                        lost.push(format!("{k} ({})", crate::i18n::trf("{} ligne(s)", &[&(n - k_kept).to_string()])));
                        continue;
                    }
                }
                lost.push(k);
            }
            cur
        }
        _ => return (T::default(), vec![crate::i18n::tr("tout le fichier")]),
    };
    (serde_json::from_value(fixed).unwrap_or_default(), lost)
}

/// Écriture sûre : fichier temporaire forcé sur le disque, version précédente gardée en copie de secours,
/// puis renommage. Une coupure à n'importe quel moment laisse toujours une version lisible.
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec(value)?)?;
        f.sync_all()?;
    }
    if path.exists() {
        let _ = fs::rename(path, backup_path(path));
    }
    fs::rename(&tmp, path)?;
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        if let Ok(d) = fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
    Ok(())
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
    /// barre de favoris sous la barre d'adresse : "always", "newtab" (sur les nouveaux onglets), "never"
    #[serde(default = "bar_default")]
    pub bookmarks_bar: String,
    /// boutons facultatifs affichés dans la barre d'outils (les autres restent dans le menu ⋮)
    #[serde(default = "toolbar_default")]
    pub toolbar_buttons: Vec<String>,
    /// Fonctions coupées (Paramètres > Fonctions) : cachées partout, sans travail en arrière-plan
    #[serde(default)]
    pub features_off: Vec<String>,
    /// langue vers laquelle les scans et les pages sont traduits : "" (celle de l'interface), "fr", "en", "zh", "tr"
    #[serde(default)]
    pub scans_target: String,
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
    /// langue de l'interface : « auto » (celle du système), « fr », « en », « zh »
    pub language: String,
    /// synchronisation avec le téléphone par le réseau local
    pub sync_enabled: bool,
    // Claude
    pub claude_enabled: bool,
    pub claude_allow_actions: bool,
    pub claude_blocked_sites: Vec<String>,
    // Sécurité des sites (contrôle passif)
    pub security_checks: bool,
    pub security_ignored: Vec<String>,
    /// dernière version lancée (pour l'avis « nouveautés » après une mise à jour)
    pub seen_version: String,
    // Onglets et confort
    /// onglets dans une barre sur le côté (avec la barre d'adresse)
    pub vertical_tabs: bool,
    /// clic droit maintenu + glisser dans une page : retour, avancer, fermer…
    pub mouse_gestures: bool,
    /// « yt chat » cherche sur YouTube…
    pub search_keywords: Vec<SearchKeyword>,
    /// raccourcis changés par l'utilisateur : action → touches (« ctrl+shift+84 »), à la place de ceux d'origine
    pub shortcuts: std::collections::BTreeMap<String, Vec<String>>,
    /// zoom retenu par site (100 % non noté)
    pub zoom_sites: std::collections::BTreeMap<String, f64>,
    /// garder le texte des pages visitées pour les retrouver par un mot (sur le PC seulement)
    pub history_text: bool,
    /// mode lecture des articles : taille, police, thème, largeur, vitesse de la voix
    pub reader_prefs: ReaderPrefs,
    /// sites assombris : "off", "auto" (comme Windows), "on" (toujours)
    pub dark_mode: String,
    /// sites toujours assombris / jamais assombris
    pub dark_on: Vec<String>,
    pub dark_off: Vec<String>,
    /// sites où la sélection et la copie du texte sont débloquées (sites qui les empêchent)
    pub copy_sites: Vec<String>,
    /// passer les passages sponsorisés des vidéos YouTube (SponsorBlock)
    pub sponsorblock: bool,
    /// installer tout seul les nouvelles versions publiées sur GitHub (vérifiées)
    pub auto_update: bool,
    /// version choisie à la main (« v0.3.5 ») : pas de mise à jour automatique tant qu'elle est choisie
    pub update_pin: String,
    /// mode économie : "off", "battery" (sur batterie), "on"
    pub eco_mode: String,
    /// couleur d'accent de l'interface (« #2563eb »), vide : celle d'origine
    pub accent: String,
    /// fond de la page Nouvel onglet : "" (aucun), un fond proposé, ou "image"
    pub newtab_bg: String,
    /// Linux : réglage du rendu WebKitGTK ("auto", "compat", "nogpu", "x11"), au prochain démarrage
    pub linux_display: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ReaderPrefs {
    pub size: u32,
    pub font: String,
    pub theme: String,
    pub width: u32,
    pub rate: f64,
}

impl Default for ReaderPrefs {
    fn default() -> Self {
        Self { size: 20, font: "serif".into(), theme: "auto".into(), width: 720, rate: 1.0 }
    }
}

impl ReaderPrefs {
    /// Valeurs venues d'une page : ramenées dans des bornes raisonnables.
    pub fn sanitized(mut self) -> Self {
        self.size = self.size.clamp(14, 32);
        self.width = self.width.clamp(480, 1100);
        self.rate = if self.rate.is_finite() { self.rate.clamp(0.5, 2.0) } else { 1.0 };
        if !matches!(self.font.as_str(), "serif" | "sans") {
            self.font = "serif".into();
        }
        if !matches!(self.theme.as_str(), "light" | "sepia" | "dark" | "auto") {
            self.theme = "auto".into();
        }
        self
    }
}

/// Mot-clé de recherche : « yt chat » → recherche « chat » sur YouTube.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SearchKeyword {
    pub kw: String,
    pub name: String,
    /// adresse avec %s à la place de ce qui est cherché
    pub url: String,
}

pub fn default_keywords() -> Vec<SearchKeyword> {
    [
        ("yt", "YouTube", "https://www.youtube.com/results?search_query=%s"),
        ("w", "Wikipédia", "https://fr.wikipedia.org/w/index.php?search=%s"),
        ("g", "Google", "https://www.google.com/search?q=%s"),
        ("i", "Google Images", "https://www.google.com/search?tbm=isch&q=%s"),
        ("m", "Google Maps", "https://www.google.com/maps/search/%s"),
        ("d", "DuckDuckGo", "https://duckduckgo.com/?q=%s"),
        ("tr", "Google Traduction", "https://translate.google.com/?sl=auto&tl=fr&text=%s"),
        ("a", "Amazon", "https://www.amazon.fr/s?k=%s"),
        ("lbc", "Leboncoin", "https://www.leboncoin.fr/recherche?text=%s"),
        ("gh", "GitHub", "https://github.com/search?q=%s"),
        ("md", "MangaDex", "https://mangadex.org/search?q=%s"),
    ]
    .iter()
    .map(|(k, n, u)| SearchKeyword { kw: k.to_string(), name: n.to_string(), url: u.to_string() })
    .collect()
}

/// « yt chat noir » → (YouTube, adresse de recherche). Rien si le premier mot n'est pas un mot-clé
/// ou s'il n'y a rien à chercher après.
pub fn keyword_search(input: &str, kws: &[SearchKeyword]) -> Option<(String, String)> {
    let t = input.trim_start();
    let (first, rest) = t.split_once(char::is_whitespace)?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let k = kws.iter().find(|k| !k.kw.is_empty() && k.kw.eq_ignore_ascii_case(first))?;
    if !(k.url.starts_with("https://") || k.url.starts_with("http://")) || !k.url.contains("%s") {
        return None;
    }
    // espaces en %20 : valable dans un chemin (Google Maps) comme dans une requête
    Some((k.name.clone(), k.url.replace("%s", &crate::util::percent_encode(rest).replace('+', "%20"))))
}

/// Raccourci clavier modifiable : action, nom affiché, touches d'origine.
/// Une touche s'écrit « ctrl+shift+alt+N » (modificateurs dans cet ordre, N = code de touche Windows).
pub struct Shortcut {
    pub action: &'static str,
    pub label: &'static str,
    pub keys: &'static [&'static str],
}

pub const SHORTCUTS: &[Shortcut] = &[
    Shortcut { action: "newTab", label: "Nouvel onglet", keys: &["ctrl+84", "ctrl+78"] },
    Shortcut { action: "closeTab", label: "Fermer l'onglet", keys: &["ctrl+87", "ctrl+115"] },
    Shortcut { action: "reopenTab", label: "Rouvrir l'onglet fermé", keys: &["ctrl+shift+84"] },
    Shortcut { action: "nextTab", label: "Onglet suivant", keys: &["ctrl+9", "ctrl+34"] },
    Shortcut { action: "prevTab", label: "Onglet précédent", keys: &["ctrl+shift+9", "ctrl+33"] },
    Shortcut { action: "moveTabLeft", label: "Déplacer l'onglet à gauche", keys: &["ctrl+shift+33"] },
    Shortcut { action: "moveTabRight", label: "Déplacer l'onglet à droite", keys: &["ctrl+shift+34"] },
    Shortcut { action: "pinTab", label: "Épingler ou détacher l'onglet", keys: &[] },
    Shortcut { action: "duplicateTab", label: "Dupliquer l'onglet", keys: &[] },
    Shortcut { action: "tabSearch", label: "Chercher parmi les onglets", keys: &["ctrl+shift+65"] },
    Shortcut { action: "togglePrivate", label: "Navigation privée", keys: &["ctrl+shift+78"] },
    Shortcut { action: "focusAddress", label: "Aller à la barre d'adresse", keys: &["ctrl+76", "ctrl+shift+76", "117", "alt+68"] },
    Shortcut { action: "reload", label: "Actualiser", keys: &["116", "ctrl+82"] },
    Shortcut { action: "find", label: "Rechercher dans la page", keys: &["ctrl+70"] },
    Shortcut { action: "star", label: "Ajouter aux favoris", keys: &["ctrl+68"] },
    Shortcut { action: "bookmarks", label: "Favoris", keys: &["ctrl+shift+79"] },
    Shortcut { action: "history", label: "Historique", keys: &["ctrl+72"] },
    Shortcut { action: "downloads", label: "Téléchargements", keys: &["ctrl+74"] },
    Shortcut { action: "library", label: "Bibliothèque de scans", keys: &["ctrl+shift+66"] },
    Shortcut { action: "scans", label: "Traduire les scans", keys: &["alt+84"] },
    Shortcut { action: "reader", label: "Mode lecture", keys: &["120"] },
    Shortcut { action: "speak", label: "Lire à voix haute", keys: &["ctrl+shift+85"] },
    Shortcut { action: "later", label: "Lire plus tard (garder l'article hors ligne)", keys: &["alt+76"] },
    Shortcut { action: "pip", label: "Vidéo flottante", keys: &["alt+80"] },
    Shortcut { action: "screenshot", label: "Capture de la page", keys: &["ctrl+shift+83"] },
    Shortcut { action: "darkSite", label: "Mode sombre pour ce site", keys: &["alt+shift+68"] },
    Shortcut { action: "copySite", label: "Débloquer la copie sur ce site", keys: &["alt+shift+67"] },
    Shortcut { action: "fullscreen", label: "Plein écran", keys: &["122"] },
];

/// « ctrl+shift+84 » à partir des touches appuyées.
pub fn combo(ctrl: bool, shift: bool, alt: bool, vk: u32) -> String {
    let mut s = String::new();
    if ctrl {
        s.push_str("ctrl+");
    }
    if shift {
        s.push_str("shift+");
    }
    if alt {
        s.push_str("alt+");
    }
    s.push_str(&vk.to_string());
    s
}

/// Une touche valable : au moins un modificateur, sauf pour les touches de fonction (F1 à F24).
pub fn valid_combo(c: &str) -> bool {
    let parts: Vec<&str> = c.split('+').collect();
    let Some(vk) = parts.last().and_then(|v| v.parse::<u32>().ok()) else { return false };
    let mods = &parts[..parts.len() - 1];
    if !mods.iter().all(|m| matches!(*m, "ctrl" | "shift" | "alt")) || !(1..=254).contains(&vk) {
        return false;
    }
    // Ctrl+A, C, V, X, Y, Z servent à écrire : ils restent aux champs de texte
    if mods == ["ctrl"] && matches!(vk, 65 | 67 | 86 | 88 | 89 | 90) {
        return false;
    }
    // Maj seule n'est pas un raccourci (elle sert à écrire)
    let fkey = (0x70..=0x87).contains(&vk);
    fkey || mods.iter().any(|m| *m != "shift")
}

/// Table touches → action, avec les changements de l'utilisateur (Ctrl+1 à Ctrl+9 : onglets 1 à 9).
pub fn shortcut_table(over: &std::collections::BTreeMap<String, Vec<String>>) -> std::collections::HashMap<String, String> {
    let mut m = std::collections::HashMap::new();
    for d in 1..=9u32 {
        m.insert(combo(true, false, false, 0x30 + d), format!("tab{d}"));
    }
    for sc in SHORTCUTS {
        let keys: Vec<String> = match over.get(sc.action) {
            Some(v) => v.iter().filter(|k| valid_combo(k)).cloned().collect(),
            None => sc.keys.iter().map(|k| k.to_string()).collect(),
        };
        for k in keys {
            m.insert(k, sc.action.to_string());
        }
    }
    m
}

/// Groupe d'onglets : nom, couleur, replié ou non.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct TabGroup {
    pub id: u32,
    pub name: String,
    pub color: String,
    #[serde(default)]
    pub collapsed: bool,
}

pub const GROUP_COLORS: &[(&str, &str)] = &[
    ("grey", "Gris"),
    ("blue", "Bleu"),
    ("red", "Rouge"),
    ("yellow", "Jaune"),
    ("green", "Vert"),
    ("pink", "Rose"),
    ("purple", "Violet"),
    ("cyan", "Cyan"),
    ("orange", "Orange"),
];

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
            scans_target: String::new(),
            bookmarks_bar: bar_default(),
            toolbar_buttons: toolbar_default(),
            features_off: Vec::new(),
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
            language: "auto".into(),
            sync_enabled: false,
            claude_enabled: false,
            claude_allow_actions: false,
            security_checks: true,
            security_ignored: Vec::new(),
            seen_version: String::new(),
            vertical_tabs: false,
            mouse_gestures: true,
            search_keywords: default_keywords(),
            shortcuts: Default::default(),
            zoom_sites: Default::default(),
            history_text: true,
            reader_prefs: ReaderPrefs::default(),
            dark_mode: "off".into(),
            dark_on: Vec::new(),
            dark_off: Vec::new(),
            copy_sites: Vec::new(),
            sponsorblock: true,
            auto_update: true,
            update_pin: String::new(),
            eco_mode: "battery".into(),
            accent: String::new(),
            newtab_bg: String::new(),
            linux_display: "auto".into(),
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
    ("Paramètres", "allSettings"),
    ("Réglages rapides", "panel:settings"),
    ("Historique", "panel:history"),
    ("Téléchargements", "panel:downloads"),
    ("Favoris", "panel:bookmarks"),
    ("Nettoyage et optimisation du PC", "panel:system"),
    ("Bouclier et bloqueur de pubs", "panel:shield"),
    ("Vols pas chers", "vols"),
    ("Nouveautés de RustNgo", "nouveautes"),
    ("Navigation privée", "togglePrivate"),
    ("Rouvrir l'onglet fermé", "reopenTab"),
    ("Rechercher dans la page", "find"),
    ("Bibliothèque de scans", "panel:library"),
    ("Mode lecture", "reader"),
    ("Lire à voix haute", "speak"),
    ("Capture de la page", "screenshot"),
    ("Mode sombre pour ce site", "darkSite"),
    ("Débloquer la copie sur ce site", "copySite"),
    ("Vidéo flottante", "pip"),
    ("Épingler ou détacher l'onglet", "pinTab"),
    ("Dupliquer l'onglet", "duplicateTab"),
    ("Onglets sur le côté", "verticalTabs"),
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
        // nom français ou nom dans la langue de l'interface (« settings » trouve Paramètres)
        for (name, act) in COMMANDS {
            let shown = crate::i18n::tr(name);
            let words: Vec<String> = format!("{} {}", fold(name), fold(&shown)).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
            if toks.iter().all(|t| words.iter().any(|w| w.starts_with(t))) {
                out.push(Sugg { kind: "cmd", title: shown, url: String::new(), tab: None, act: act.to_string() });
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

fn bar_default() -> String {
    "newtab".into()
}

/// Boutons facultatifs de la barre d'outils, dans l'ordre d'affichage.
pub const TOOLBAR_BUTTONS: [&str; 10] = ["priv", "extensions", "vols", "scans", "library", "bookmarks", "downloads", "history", "system", "claude"];

/// Fonctions qu'on peut couper (Paramètres > Fonctions).
pub const FEATURES: [&str; 7] = ["vols", "scans", "library", "extensions", "system", "sync", "claude"];

impl Settings {
    /// Fonction affichée et active ?
    pub fn feature(&self, key: &str) -> bool {
        !self.features_off.iter().any(|k| k == key)
    }
}

/// Fonction dont dépend un bouton de la barre, une commande ou un panneau (None : toujours là).
pub fn feature_of(what: &str) -> Option<&'static str> {
    Some(match what.trim_start_matches("panel:") {
        "vols" => "vols",
        "scans" => "scans",
        "library" => "library",
        "extensions" => "extensions",
        "system" => "system",
        "sync" => "sync",
        "claude" => "claude",
        _ => return None,
    })
}

/// Barre d'outils de départ, épurée : le reste est dans le menu ⋮.
pub fn toolbar_default() -> Vec<String> {
    ["extensions", "scans", "library", "downloads"].iter().map(|s| s.to_string()).collect()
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
    /// petite icône du site (image en data:), retenue à la visite
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
}

/// Dossier des favoris rangés dans la barre (même nom que les favoris importés de Chrome ou d'Edge).
pub const BAR: &str = "Barre de favoris";

/// Chemin de dossier saisi par l'utilisateur : « Bookmarks bar/Games » → « Barre de favoris / Games »
/// (les niveaux sont séparés par « / », comme dans l'import des autres navigateurs).
/// Les noms des dossiers de base sont acceptés traduits ; « Mes favoris » (ou vide) = pas de dossier.
pub fn folder_path(input: &str) -> String {
    let mut parts: Vec<String> = input.split('/').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    if let Some(first) = parts.first_mut() {
        for base in [BAR, "Autres favoris", "Favoris sur mobile", "Mes favoris"] {
            if first.eq_ignore_ascii_case(base) || first.to_lowercase() == crate::i18n::tr(base).to_lowercase() {
                *first = base.to_string();
            }
        }
    }
    if parts.first().map(|f| f == "Mes favoris").unwrap_or(false) {
        parts.remove(0);
    }
    parts.join(" / ")
}

/// Ce que montre la barre de favoris, dans l'ordre.
#[derive(Debug, Clone, PartialEq)]
pub enum BarEntry {
    Link { url: String, title: String, icon: String },
    /// sous-dossier de la barre (nom affiché, chemin complet)
    Folder { name: String, path: String },
}

/// Contenu d'un dossier pour un menu : ses favoris et ses sous-dossiers (chemins complets).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct FolderView {
    pub links: Vec<(String, String)>,
    pub folders: Vec<String>,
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
            self.items.push(Bookmark { url: url.into(), title: title.into(), folder: String::new(), added: now, icon: String::new() });
            true
        }
    }

    /// La barre : les favoris sans dossier et ceux de « Barre de favoris », puis ses sous-dossiers,
    /// dans l'ordre de la liste (qu'on change en les faisant glisser).
    pub fn bar(&self) -> Vec<BarEntry> {
        let sub = format!("{BAR} / ");
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for b in &self.items {
            if b.folder.is_empty() || b.folder == BAR {
                out.push(BarEntry::Link { url: b.url.clone(), title: b.title.clone(), icon: b.icon.clone() });
            } else if let Some(rest) = b.folder.strip_prefix(&sub) {
                let name = rest.split(" / ").next().unwrap_or(rest).to_string();
                if seen.insert(name.clone()) {
                    out.push(BarEntry::Folder { path: format!("{sub}{name}"), name });
                }
            }
        }
        out
    }

    /// Favoris rangés ailleurs que dans la barre (« Autres favoris », favoris du téléphone…) ?
    pub fn has_others(&self) -> bool {
        self.items.iter().any(|b| !b.folder.is_empty() && b.folder != BAR && !b.folder.starts_with(&format!("{BAR} / ")))
    }

    /// Dossiers du premier niveau hors de la barre (pour le menu « Autres favoris »).
    pub fn other_roots(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for b in &self.items {
            if b.folder.is_empty() || b.folder == BAR || b.folder.starts_with(&format!("{BAR} / ")) {
                continue;
            }
            let root = b.folder.split(" / ").next().unwrap_or(&b.folder).to_string();
            if !out.contains(&root) {
                out.push(root);
            }
        }
        out
    }

    /// Ce que contient un dossier (chemin complet) : ses favoris et ses sous-dossiers directs.
    pub fn folder(&self, path: &str) -> FolderView {
        let sub = format!("{path} / ");
        let mut v = FolderView::default();
        for b in &self.items {
            if b.folder == path {
                v.links.push((b.url.clone(), b.title.clone()));
            } else if let Some(rest) = b.folder.strip_prefix(&sub) {
                let child = format!("{sub}{}", rest.split(" / ").next().unwrap_or(rest));
                if !v.folders.contains(&child) {
                    v.folders.push(child);
                }
            }
        }
        v
    }

    /// Tous les dossiers existants (pour ranger un favori).
    pub fn folders(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for b in &self.items {
            if b.folder.is_empty() {
                continue;
            }
            // le dossier et chacun de ses parents
            let parts: Vec<&str> = b.folder.split(" / ").collect();
            for i in 1..=parts.len() {
                let f = parts[..i].join(" / ");
                if !out.contains(&f) {
                    out.push(f);
                }
            }
        }
        out.sort_by_key(|a| a.to_lowercase());
        out
    }

    /// Modifie un favori (titre, adresse, dossier) ; faux s'il n'existe pas ou si l'adresse est déjà prise.
    pub fn edit(&mut self, url: &str, title: &str, new_url: &str, folder: &str) -> bool {
        let new_url = new_url.trim();
        if new_url.is_empty() || (new_url != url && self.contains(new_url)) {
            return false;
        }
        let Some(b) = self.items.iter_mut().find(|b| b.url == url) else { return false };
        b.title = title.trim().to_string();
        if b.url != new_url {
            b.icon.clear();
        }
        b.url = new_url.to_string();
        b.folder = folder_path(folder);
        self.dirty = true;
        true
    }

    /// Place un favori juste avant un autre (glisser dans la barre) ; `before` vide : tout au bout.
    /// Un favori glissé dans la barre y entre (il quitte son dossier).
    pub fn move_before(&mut self, url: &str, before: &str) {
        let Some(from) = self.items.iter().position(|b| b.url == url) else { return };
        let mut b = self.items.remove(from);
        let on_bar = b.folder.is_empty() || b.folder == BAR;
        if !on_bar {
            b.folder = String::new();
        }
        let to = if before.is_empty() { None } else { self.items.iter().position(|x| x.url == before) };
        match to {
            Some(i) => self.items.insert(i, b),
            None => {
                // après le dernier favori de la barre
                let last = self.items.iter().rposition(|x| x.folder.is_empty() || x.folder == BAR).map(|i| i + 1).unwrap_or(self.items.len());
                self.items.insert(last, b)
            }
        }
        self.dirty = true;
    }

    /// Icône du site retenue pour ses favoris (petite image seulement).
    pub fn set_icon(&mut self, url: &str, icon: &str) {
        if icon.len() > 12_000 || !(icon.starts_with("data:image/") || icon.starts_with("https://")) {
            return;
        }
        for b in self.items.iter_mut().filter(|b| b.url == url && b.icon != icon) {
            b.icon = icon.to_string();
            self.dirty = true;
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
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub group: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Session {
    pub tabs: Vec<SessionTab>,
    pub active: usize,
    #[serde(default)]
    pub groups: Vec<TabGroup>,
}

/// Ordre des onglets : les épinglés d'abord, puis chaque groupe d'un seul tenant (à la place de
/// son premier onglet). Renvoie l'ordre des indices ; `pinned[i]`, `group[i]` décrivent l'onglet i.
pub fn tab_order(pinned: &[bool], group: &[Option<u32>]) -> Vec<usize> {
    let n = pinned.len();
    let mut out: Vec<usize> = (0..n).filter(|&i| pinned[i]).collect();
    let mut placed = vec![false; n];
    for &i in &out {
        placed[i] = true;
    }
    for i in 0..n {
        if placed[i] {
            continue;
        }
        match group[i] {
            Some(g) => {
                for j in i..n {
                    if !placed[j] && !pinned[j] && group[j] == Some(g) {
                        placed[j] = true;
                        out.push(j);
                    }
                }
            }
            None => {
                placed[i] = true;
                out.push(i);
            }
        }
    }
    out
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
    /// extensions de Chrome et d'Edge : liste, et dossiers décompressés
    pub fn extensions(&self) -> PathBuf {
        self.config.join("extensions.json")
    }
    pub fn extensions_dir(&self) -> PathBuf {
        self.data.join("extensions")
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
    /// Bibliothèque de scans : séries suivies
    pub fn library(&self) -> PathBuf {
        self.config.join("bibliotheque.json")
    }
    /// image de fond de la page Nouvel onglet (réduite, JPEG)
    pub fn newtab_image(&self) -> PathBuf {
        self.config.join("fond-nouvel-onglet.jpg")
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

    /// Dossier de test neuf.
    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rustngo-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn un_champ_invalide_ne_remet_pas_tout_a_zero() {
        // avant la 0.9.2 : un seul champ invalide remettait TOUS les réglages à zéro, en silence
        let d = tmpdir("champ");
        let p = d.join("settings.json");
        let mut s = Settings::default();
        s.homepage = "https://exemple.fr".into();
        s.suspend_after_min = 45;
        s.adblock_allowlist = vec!["site.fr".into()];
        save_json(&p, &s).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
        v["restore_session"] = serde_json::json!("pas un booléen");
        fs::write(&p, v.to_string()).unwrap();
        let (back, msg): (Settings, _) = load_json_report(&p);
        assert_eq!(back.homepage, "https://exemple.fr");
        assert_eq!(back.suspend_after_min, 45);
        assert_eq!(back.adblock_allowlist, vec!["site.fr".to_string()]);
        assert_eq!(back.restore_session, Settings::default().restore_session);
        let msg = msg.expect("un message pour l'utilisateur");
        assert!(msg.starts_with("Réglages") && msg.contains("restore_session"), "{msg}");
        // le fichier abîmé est gardé à côté
        assert!(fs::read_dir(&d).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains(".abime-")));
    }

    #[test]
    fn fichier_coupe_reprend_la_version_precedente() {
        let d = tmpdir("coupe");
        let p = d.join("bookmarks.json");
        let v1 = vec![HistoryEntry { url: "https://un.fr".into(), title: "Un".into(), ts: 1 }];
        let mut v2 = v1.clone();
        v2.push(HistoryEntry { url: "https://deux.fr".into(), title: "Deux".into(), ts: 2 });
        save_json(&p, &v1).unwrap();
        save_json(&p, &v2).unwrap();
        // la copie de secours est la version précédente
        let bak: Vec<HistoryEntry> = serde_json::from_str(&fs::read_to_string(backup_path(&p)).unwrap()).unwrap();
        assert_eq!(bak.len(), 1);
        // fichier coupé en plein milieu (coupure de courant, disque plein…)
        let full = fs::read_to_string(&p).unwrap();
        fs::write(&p, &full[..full.len() / 2]).unwrap();
        let (back, msg): (Vec<HistoryEntry>, _) = load_json_report(&p);
        assert_eq!(back.len(), 1);
        assert!(msg.unwrap().contains("version précédente"));
        // fichier disparu entre deux étapes d'un enregistrement : la copie de secours
        fs::remove_file(&p).unwrap();
        let (back, msg): (Vec<HistoryEntry>, _) = load_json_report(&p);
        assert_eq!(back.len(), 1);
        assert!(msg.is_some());
    }

    #[test]
    fn une_ligne_illisible_n_efface_pas_la_liste() {
        let d = tmpdir("ligne");
        let p = d.join("history.json");
        fs::write(&p, r#"[{"url":"https://a.fr","title":"A","ts":1},{"url":5,"title":"B","ts":2},{"url":"https://c.fr","title":"C","ts":3}]"#).unwrap();
        let (back, msg): (Vec<HistoryEntry>, _) = load_json_report(&p);
        assert_eq!(back.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), vec!["A", "C"]);
        assert!(msg.unwrap().contains("1 ligne"));
        // un fichier sain : aucun message
        save_json(&p, &back).unwrap();
        let (_, msg): (Vec<HistoryEntry>, _) = load_json_report(&p);
        assert!(msg.is_none());
    }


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
        let favs = vec![Bookmark { url: "https://atsu.moe/".into(), title: "Atsu".into(), folder: String::new(), added: 0, icon: String::new() }];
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
        let s = omnibox("param", &tabs, &favs, &h, false, 8);
        assert_eq!(s[1].act, "allSettings");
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

    #[test]
    fn mots_cles_de_recherche() {
        let k = super::default_keywords();
        let (name, url) = super::keyword_search("yt chat noir", &k).unwrap();
        assert_eq!(name, "YouTube");
        assert_eq!(url, "https://www.youtube.com/results?search_query=chat%20noir");
        assert!(super::keyword_search("YT  chat", &k).is_some());
        assert!(super::keyword_search("yt", &k).is_none());
        assert!(super::keyword_search("yt   ", &k).is_none());
        assert!(super::keyword_search("youtube chat", &k).is_none());
        // un mot-clé mal réglé (pas d'adresse web) ne fait rien
        let bad = vec![super::SearchKeyword { kw: "x".into(), name: "X".into(), url: "javascript:alert(%s)".into() }];
        assert!(super::keyword_search("x 1", &bad).is_none());
    }

    #[test]
    fn ordre_des_onglets() {
        // épinglés d'abord, groupes d'un seul tenant à la place de leur premier onglet
        let pinned = [false, false, true, false, false, false];
        let group = [None, Some(1), None, Some(2), Some(1), None];
        assert_eq!(super::tab_order(&pinned, &group), vec![2, 0, 1, 4, 3, 5]);
        assert_eq!(super::tab_order(&[false; 3], &[None; 3]), vec![0, 1, 2]);
    }

    #[test]
    fn raccourcis() {
        use std::collections::BTreeMap;
        let t = super::shortcut_table(&BTreeMap::new());
        assert_eq!(t.get("ctrl+84").map(String::as_str), Some("newTab"));
        assert_eq!(t.get("ctrl+51").map(String::as_str), Some("tab3"));
        assert_eq!(t.get("122").map(String::as_str), Some("fullscreen"));
        let mut over = BTreeMap::new();
        over.insert("newTab".to_string(), vec!["ctrl+alt+78".to_string(), "65".to_string()]);
        let t = super::shortcut_table(&over);
        assert_eq!(t.get("ctrl+alt+78").map(String::as_str), Some("newTab"));
        assert!(t.get("ctrl+84").is_none());
        // une lettre seule n'est pas un raccourci (elle sert à écrire)
        assert!(t.get("65").is_none());
        assert!(super::valid_combo("120") && super::valid_combo("alt+80") && !super::valid_combo("shift+65") && !super::valid_combo("ctrl+x") && !super::valid_combo("ctrl+67"));
    }
    #[test]
    fn chemin_de_dossier() {
        assert_eq!(folder_path(" Barre de favoris/Jeux "), "Barre de favoris / Jeux");
        assert_eq!(folder_path("barre de favoris"), BAR);
        assert_eq!(folder_path("Mes favoris"), "");
        assert_eq!(folder_path("/Docs//Rust/"), "Docs / Rust");
    }

    #[test]
    fn barre_de_favoris() {
        let mk = |u: &str, f: &str| Bookmark { url: u.into(), title: u.into(), folder: f.into(), added: 0, icon: String::new() };
        let mut b = Bookmarks {
            items: vec![
                mk("https://a.fr/", ""),
                mk("https://b.fr/", "Barre de favoris"),
                mk("https://c.fr/", "Barre de favoris / Jeux"),
                mk("https://d.fr/", "Barre de favoris / Jeux / Rétro"),
                mk("https://e.fr/", "Autres favoris"),
            ],
            dirty: false,
        };
        let bar = b.bar();
        assert_eq!(bar.len(), 3);
        assert!(matches!(&bar[2], BarEntry::Folder { name, path } if name == "Jeux" && path == "Barre de favoris / Jeux"));
        let jeux = b.folder("Barre de favoris / Jeux");
        assert_eq!(jeux.links, vec![("https://c.fr/".to_string(), "https://c.fr/".to_string())]);
        assert_eq!(jeux.folders, vec!["Barre de favoris / Jeux / Rétro".to_string()]);
        assert!(b.has_others());
        assert_eq!(b.other_roots(), vec!["Autres favoris".to_string()]);
        assert!(b.folders().contains(&"Barre de favoris / Jeux / Rétro".to_string()));
        // glisser e.fr dans la barre, avant a.fr : il quitte « Autres favoris »
        b.move_before("https://e.fr/", "https://a.fr/");
        assert_eq!(b.items[0].url, "https://e.fr/");
        assert_eq!(b.items[0].folder, "");
        // déposer a.fr au bout de la barre
        b.move_before("https://a.fr/", "");
        let urls: Vec<String> = b.bar().iter().filter_map(|e| match e { BarEntry::Link { url, .. } => Some(url.clone()), _ => None }).collect();
        assert_eq!(urls, vec!["https://e.fr/", "https://b.fr/", "https://a.fr/"]);
        assert!(b.edit("https://b.fr/", "Bé", "https://b.fr/x", "Autres favoris"));
        assert!(!b.edit("https://b.fr/x", "Bé", "https://e.fr/", ""));
        b.set_icon("https://e.fr/", "data:image/png;base64,AAAA");
        assert_eq!(b.items[0].icon, "data:image/png;base64,AAAA");
        b.set_icon("https://e.fr/", "javascript:alert(1)");
        assert_eq!(b.items[0].icon, "data:image/png;base64,AAAA");
    }

}
