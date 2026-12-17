//! Extensions de Chrome et d'Edge (Windows) : trouver l'extension d'un lien de boutique, la
//! télécharger (paquet .crx), la décompresser dans le dossier de RustNgo et lire son manifeste.
//! L'installation elle-même passe par WebView2 (`AddBrowserExtension`), côté application.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// Boutique d'où vient une extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Store {
    Chrome,
    Edge,
    /// dossier décompressé choisi sur le PC (mode développeur)
    Folder,
}

/// Identifiant d'extension : 32 lettres de a à p.
pub fn is_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// Lien de boutique (ou identifiant seul) → boutique et identifiant.
/// Chrome : chromewebstore.google.com/detail/nom/ID, chrome.google.com/webstore/detail/nom/ID ;
/// Edge : microsoftedge.microsoft.com/addons/detail/nom/ID.
pub fn store_id(input: &str) -> Option<(Store, String)> {
    let t = input.trim();
    if is_id(t) {
        return Some((Store::Chrome, t.to_string()));
    }
    let low = t.to_lowercase();
    let rest = low.strip_prefix("https://").or_else(|| low.strip_prefix("http://")).unwrap_or(&low);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let store = match host {
        "chromewebstore.google.com" | "chrome.google.com" => Store::Chrome,
        "microsoftedge.microsoft.com" => Store::Edge,
        _ => return None,
    };
    let path = path.split(['?', '#']).next().unwrap_or("");
    if !path.contains("detail/") {
        return None;
    }
    path.split('/').find(|p| is_id(p)).map(|id| (store, id.to_string()))
}

/// Téléchargement lancé par le bouton d'une boutique (« Ajouter à Chrome », « Obtenir ») : un paquet .crx.
pub fn is_crx_download(url: &str, path: &str) -> bool {
    let low = url.to_lowercase();
    let name = path.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    name.ends_with(".crx")
        || low.contains("clients2.google.com/service/update2/crx")
        || low.contains("clients2.googleusercontent.com/crx/")
        || low.contains("edge.microsoft.com/extensionwebstorebase/")
}

/// Ce que RustNgo installe pour ce téléchargement : l'identifiant (boutique de Chrome), ou le lien
/// d'Edge Add-ons si le paquet vient d'Edge. Le nom du fichier commence par l'identifiant
/// (« gighmmpiobklfepjocnamgkkbiglidom_31979.crx ») ; sinon il est dans l'adresse (« x=id%3D… »).
pub fn crx_download_id(url: &str, path: &str) -> Option<String> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    let from_name = name.get(..32).filter(|p| is_id(p)).map(|p| p.to_string());
    let low = url.to_lowercase();
    let from_url = || {
        let q = low.replace("%3d", "=").replace("%26", "&");
        q.split(['?', '&']).filter_map(|kv| kv.strip_prefix("x=id=").or_else(|| kv.strip_prefix("id="))).find_map(|v| v.get(..32).filter(|p| is_id(p)).map(|p| p.to_string()))
    };
    let id = from_name.or_else(from_url)?;
    if low.contains("edge.microsoft.com") || low.contains("microsoftedge.microsoft.com") {
        Some(format!("https://microsoftedge.microsoft.com/addons/detail/x/{id}"))
    } else {
        Some(id)
    }
}

/// Adresse du paquet .crx (le serveur redirige vers le fichier).
pub fn crx_url(store: Store, id: &str, chrome_version: &str) -> Option<String> {
    match store {
        Store::Chrome => Some(format!(
            "https://clients2.google.com/service/update2/crx?response=redirect&prodversion={chrome_version}&acceptformat=crx2,crx3&x=id%3D{id}%26uc"
        )),
        Store::Edge => Some(format!(
            "https://edge.microsoft.com/extensionwebstorebase/v1/crx?response=redirect&prod=chromiumcrx&prodchannel=&x=id%3D{id}%26installsource%3Dondemand%26uc"
        )),
        Store::Folder => None,
    }
}

/// Paquet .crx (version 2 ou 3) → archive zip qu'il contient, et clé publique de l'éditeur
/// (celle dont l'empreinte donne l'identifiant de l'extension, quand on la trouve).
pub fn crx_parts(data: &[u8]) -> Result<(&[u8], Option<Vec<u8>>), String> {
    if data.starts_with(b"PK\x03\x04") {
        return Ok((data, None));
    }
    if data.len() < 16 || &data[..4] != b"Cr24" {
        return Err(crate::i18n::tr("ce n'est pas un paquet d'extension"));
    }
    let u32_at = |i: usize| u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
    match u32_at(4) {
        2 => {
            let (kl, sl) = (u32_at(8), u32_at(12));
            let start = 16usize.checked_add(kl).and_then(|x| x.checked_add(sl)).filter(|s| *s <= data.len()).ok_or_else(|| crate::i18n::tr("paquet tronqué"))?;
            Ok((&data[start..], Some(data[16..16 + kl].to_vec())))
        }
        3 => {
            let hl = u32_at(8);
            let start = 12usize.checked_add(hl).filter(|s| *s <= data.len()).ok_or_else(|| crate::i18n::tr("paquet tronqué"))?;
            Ok((&data[start..], crx3_key(&data[12..start])))
        }
        v => Err(crate::i18n::trf("paquet de version {} inconnu", &[&v])),
    }
}

/// En-tête CRX3 (protobuf CrxFileHeader) : clé publique RSA dont l'empreinte donne l'identifiant
/// annoncé dans les données signées (champ 10000 → crx_id).
fn crx3_key(h: &[u8]) -> Option<Vec<u8>> {
    let fields = proto_fields(h)?;
    // identifiant (16 octets) de l'extension, dans les données signées
    let crx_id = fields.iter().find(|(n, _)| *n == 10000).and_then(|(_, v)| proto_fields(v)).and_then(|f| f.into_iter().find(|(n, _)| *n == 1).map(|(_, v)| v.to_vec()));
    let keys: Vec<Vec<u8>> = fields
        .iter()
        .filter(|(n, _)| *n == 2 || *n == 3)
        .filter_map(|(_, proof)| proto_fields(proof).and_then(|f| f.into_iter().find(|(n, _)| *n == 1).map(|(_, k)| k.to_vec())))
        .collect();
    match crx_id {
        Some(want) => keys.into_iter().find(|k| key_digest(k)[..16] == want[..]),
        None => keys.into_iter().next(),
    }
}

/// Champs « longueur + octets » d'un message protobuf (les autres types sont sautés).
fn proto_fields(mut b: &[u8]) -> Option<Vec<(u64, &[u8])>> {
    fn varint(b: &mut &[u8]) -> Option<u64> {
        let mut v = 0u64;
        for i in 0..10 {
            let (&x, rest) = b.split_first()?;
            *b = rest;
            v |= ((x & 0x7f) as u64) << (7 * i);
            if x & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }
    let mut out = Vec::new();
    while !b.is_empty() {
        let tag = varint(&mut b)?;
        let (num, wire) = (tag >> 3, tag & 7);
        match wire {
            0 => {
                varint(&mut b)?;
            }
            1 => b = b.get(8..)?,
            2 => {
                let len = varint(&mut b)? as usize;
                let (v, rest) = (b.get(..len)?, b.get(len..)?);
                out.push((num, v));
                b = rest;
            }
            5 => b = b.get(4..)?,
            _ => return None,
        }
    }
    Some(out)
}

fn key_digest(key: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(key).into()
}

/// Identifiant d'extension qui correspond à une clé publique (comme Chrome le calcule).
pub fn id_of_key(key: &[u8]) -> String {
    key_digest(key)[..16].iter().flat_map(|b| [b >> 4, b & 15]).map(|n| (b'a' + n) as char).collect()
}

/// Décompresse l'archive dans `dest` (vidé d'abord). Les chemins qui sortiraient du dossier sont
/// refusés ; le dossier `_metadata` de la boutique est laissé de côté (WebView2 refuse les noms
/// réservés qui commencent par « _ », sauf `_locales`).
pub fn unpack(zip: &[u8], dest: &Path) -> Result<usize, String> {
    let mut ar = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|e| crate::i18n::trf("archive illisible : {}", &[&e]))?;
    if dest.exists() {
        std::fs::remove_dir_all(dest).map_err(|e| format!("ancien dossier : {e}"))?;
    }
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut total = 0u64;
    let mut n = 0;
    for i in 0..ar.len() {
        let mut f = ar.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = f.enclosed_name() else { continue };
        if !safe_rel(&rel) {
            continue;
        }
        let first = rel.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
        if first.starts_with('_') && first != "_locales" {
            continue;
        }
        let out = dest.join(&rel);
        if f.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        total += f.size();
        // garde-fou contre une archive piégée ; les listes de règles des bloqueurs pèsent déjà ~350 Mo (AdBlock)
        if total > 1536 * 1024 * 1024 {
            return Err(crate::i18n::tr("extension trop grosse"));
        }
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut buf = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        std::fs::write(&out, buf).map_err(|e| e.to_string())?;
        n += 1;
    }
    if !dest.join("manifest.json").is_file() {
        return Err(crate::i18n::tr("pas de manifest.json dans l'extension"));
    }
    Ok(n)
}

fn safe_rel(p: &Path) -> bool {
    p.components().all(|c| matches!(c, Component::Normal(_)))
}

/// Ce que RustNgo retient d'une extension installée.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Installed {
    /// identifiant donné par WebView2 (celui de chrome.runtime.id)
    pub id: String,
    pub name: String,
    pub version: String,
    /// identifiant dans la boutique (vide pour un dossier)
    #[serde(default)]
    pub store_id: String,
    pub store: Option<Store>,
    pub dir: PathBuf,
    /// page de la fenêtre de l'extension (bouton dans la barre), relative au dossier
    #[serde(default)]
    pub popup: String,
    /// page d'options, relative au dossier
    #[serde(default)]
    pub options: String,
    /// icône (fichier relatif au dossier)
    #[serde(default)]
    pub icon: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// bouton dans la barre d'outils
    #[serde(default)]
    pub pinned: bool,
    /// compatibilité estimée (recalculée au démarrage et à chaque installation)
    #[serde(default)]
    pub compat: Compat,
}

fn yes() -> bool {
    true
}

/// Lit le manifeste d'une extension décompressée (nom traduit par `_locales` s'il le faut).
pub fn read_manifest(dir: &Path) -> Result<Installed, String> {
    let text = std::fs::read_to_string(dir.join("manifest.json")).map_err(|_| "manifest.json introuvable".to_string())?;
    // certains manifestes commencent par une marque d'ordre des octets
    let m: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| crate::i18n::trf("manifest.json illisible : {}", &[&e]))?;
    let locale = m["default_locale"].as_str().unwrap_or("en");
    let msg = |s: &str| -> String {
        let Some(key) = s.strip_prefix("__MSG_").and_then(|x| x.strip_suffix("__")) else { return s.to_string() };
        for loc in [crate::i18n::current().code(), locale, "en"] {
            if let Ok(t) = std::fs::read_to_string(dir.join("_locales").join(loc).join("messages.json")) {
                if let Ok(v) = serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')) {
                    // les clés ne tiennent pas compte des majuscules
                    if let Some(obj) = v.as_object() {
                        if let Some((_, e)) = obj.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
                            if let Some(m) = e["message"].as_str() {
                                return m.to_string();
                            }
                        }
                    }
                }
            }
        }
        s.to_string()
    };
    let name = msg(m["name"].as_str().unwrap_or("Extension"));
    let action = if m["action"].is_object() { &m["action"] } else { &m["browser_action"] };
    let popup = action["default_popup"].as_str().unwrap_or("").trim_start_matches('/').to_string();
    let options = m["options_ui"]["page"].as_str().or_else(|| m["options_page"].as_str()).unwrap_or("").trim_start_matches('/').to_string();
    // icône : la plus proche de 32 pixels, dans « icons » puis dans l'action
    let pick = |v: &Value| -> Option<String> {
        if let Some(s) = v.as_str() {
            return Some(s.to_string());
        }
        let obj = v.as_object()?;
        let mut best: Option<(i64, String)> = None;
        for (k, p) in obj {
            let size: i64 = k.parse().unwrap_or(0);
            let d = (size - 32).abs() + if size < 32 { 100 } else { 0 };
            if let Some(p) = p.as_str() {
                if best.as_ref().map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, p.to_string()));
                }
            }
        }
        best.map(|b| b.1)
    };
    let icon = pick(&m["icons"]).or_else(|| pick(&action["default_icon"])).unwrap_or_default().trim_start_matches('/').to_string();
    Ok(Installed {
        name: name.chars().take(80).collect(),
        version: m["version"].as_str().unwrap_or("").to_string(),
        dir: dir.to_path_buf(),
        popup,
        options,
        icon,
        enabled: true,
        ..Default::default()
    })
}

/// Compatibilité estimée d'une extension avec RustNgo (moteur WebView2), d'après son manifeste :
/// ce qui manquera, et la fonction intégrée qui fait peut-être déjà la même chose.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Compat {
    /// "ok", "partial" (une fonction importante manquera) ou "old" (format abandonné par Chrome et Edge)
    pub level: String,
    /// ce qui gênera vraiment, du plus gênant au moins gênant (phrases en français, traduites à l'affichage)
    pub issues: Vec<String>,
    /// petits manques sans conséquence pour la plupart des gens
    pub notes: Vec<String>,
    /// fonction de RustNgo qui fait déjà la même chose (vide : aucune)
    pub overlap: String,
}

/// Fonctions déjà dans RustNgo : identifiants connus (Chrome Web Store), mots du nom, phrase affichée.
const OVERLAPS: &[(&[&str], &[&str], &str)] = &[
    (
        &["cjpalhdlnbpafiamejdnhcphjbkeiagm", "ddkjiahejlhfcafbddmgiahcphecmpfh", "gighmmpiobklfepjocnamgkkbiglidom", "cfhdojbkjhnklbpkdaibdccddilifddb", "bgnkhhnnamicmpeenaelnjfhikgbkllg", "mlomiejdfkolichcflejclcbmpeaniij", "pkehgijcmpdhfbdbbnkijodmdjhbjlgp"],
        &["adblock", "ad block", "ublock", "adguard", "ad blocker", "adblocker", "bloqueur de pub", "ghostery", "privacy badger"],
        "Fait doublon avec le bloqueur intégré de RustNgo : les pages seraient filtrées deux fois (plus lent, et des sites peuvent casser). Garde l'un ou l'autre.",
    ),
    (
        &["eimadpbcbfnmbkopoojfekhnkhdbieeh"],
        &["dark reader", "dark mode", "night eye", "mode sombre", "dark theme"],
        "Fait doublon avec le mode sombre des sites de RustNgo : les deux ensemble peuvent assombrir une page deux fois.",
    ),
    (
        &["fihnjjcciajhdojfnbdddfaoknhalnja", "edibdbjcniadpccecjdfdjjppcpchdlm", "mdjildafknihdffpkfmmpnpoiajfjnjd"],
        &["care about cookies", "consent-o-matic", "cookie banner", "cookie consent", "bandeaux cookies"],
        "Fait doublon avec « Masquer les bandeaux de cookies » de RustNgo.",
    ),
    (&["mnjggcdmjocbbbhaepdhchncahnbgone"], &["sponsorblock"], "Fait doublon avec SponsorBlock, déjà intégré à RustNgo (Paramètres > Bloqueur de pubs)."),
    (
        &["aapbdbdomjkkjkaonfhkkikfgjllcleb", "cofdbpoegempjloogbagkncekinflcnj", "bpoadfkcbjbfhfodiogcnhhhpibjhbnh"],
        &["translate", "translator", "traduct", "deepl"],
        "RustNgo traduit déjà les pages, les scans et les sous-titres : cette extension fait peut-être doublon.",
    ),
    (&["jdocbkpgdakpekjlhemmfcncgdjeiika"], &["right click", "allow copy", "enable copy", "copy enabler", "clic droit"], "Fait doublon avec « Sélection et copie » du bouclier de RustNgo."),
    (&["hkgfoiooedgoejojocmhlaklaeopbecg"], &["picture-in-picture", "picture in picture"], "Fait doublon avec la vidéo flottante de RustNgo."),
    (&[], &["reader mode", "mode lecture", "just read", "mercury reader"], "Fait doublon avec le mode lecture de RustNgo."),
    (&[], &["read aloud", "text to speech", "lire à voix haute"], "RustNgo sait déjà lire une page à voix haute (⋮ > Plus d'outils)."),
];

/// Accès large aux sites (« tous les sites ») ?
fn broad_host(patterns: &[&str]) -> bool {
    patterns.iter().any(|p| matches!(*p, "<all_urls>" | "*://*/*" | "http://*/*" | "https://*/*" | "*://*/" | "https://*/"))
}

/// Analyse le manifeste : `id` (boutique ou WebView2) et `name` (nom affiché) servent aux doublons.
pub fn compat(m: &Value, id: &str, name: &str) -> Compat {
    let list = |v: &Value| -> Vec<String> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
    let perms = list(&m["permissions"]);
    let optional = list(&m["optional_permissions"]);
    let has = |p: &str| perms.iter().any(|x| x == p);
    let mv = m["manifest_version"].as_u64().unwrap_or(2);
    let mut hosts: Vec<String> = list(&m["host_permissions"]);
    hosts.extend(perms.iter().filter(|p| p.contains("://") || *p == "<all_urls>").cloned());
    if let Some(cs) = m["content_scripts"].as_array() {
        for c in cs {
            hosts.extend(list(&c["matches"]));
        }
    }
    let host_refs: Vec<&str> = hosts.iter().map(|s| s.as_str()).collect();
    let action = m["action"].is_object() || m["browser_action"].is_object() || m["page_action"].is_object();
    let mut c = Compat::default();
    let issue = |c: &mut Compat, s: &str| c.issues.push(s.to_string());
    let note = |c: &mut Compat, s: &str| c.notes.push(s.to_string());
    if mv < 3 {
        issue(&mut c, "Ancien format d'extension (Manifest V2), abandonné par Chrome et Edge : elle risque de ne pas se charger. Une version récente existe souvent dans la boutique.");
    }
    if has("proxy") {
        issue(&mut c, "Elle règle un proxy ou un VPN : RustNgo règle déjà la connexion du moteur, elle ne pourra sans doute pas le faire.");
    }
    if has("nativeMessaging") {
        issue(&mut c, "Elle a besoin d'un programme installé sur le PC (application de bureau) : cette liaison n'est pas prise en charge.");
    } else if optional.iter().any(|p| p == "nativeMessaging") {
        note(&mut c, "La liaison avec son application de bureau n'est pas prise en charge.");
    }
    if has("activeTab") && !broad_host(&host_refs) {
        issue(&mut c, "Elle n'agit sur une page qu'après un clic sur son bouton (« activeTab ») : RustNgo ne peut pas lui donner cet accès, elle risque de ne rien voir de la page.");
    }
    let side = m["side_panel"].is_object() || has("sidePanel");
    if side && !action {
        issue(&mut c, "Elle s'affiche dans un panneau latéral, qui n'existe pas dans RustNgo.");
    } else if side {
        note(&mut c, "Son panneau latéral n'existe pas dans RustNgo (sa fenêtre, oui).");
    }
    if ["bookmarks", "history", "topSites", "readingList", "sessions"].iter().any(|p| has(p)) {
        issue(&mut c, "Les favoris et l'historique de RustNgo lui restent invisibles : ils ne sont pas gérés par le moteur.");
    }
    if has("tabCapture") || has("desktopCapture") {
        issue(&mut c, "La capture de l'écran ou d'un onglet n'est pas prise en charge.");
    }
    if has("identity") {
        note(&mut c, "La connexion à un compte Google depuis l'extension peut échouer.");
    }
    if has("contextMenus") || has("menus") {
        note(&mut c, "Ses entrées dans le menu du clic droit risquent de ne pas apparaître.");
    }
    if m["commands"].as_object().map(|o| !o.is_empty()).unwrap_or(false) {
        note(&mut c, "Ses raccourcis clavier ne marchent pas.");
    }
    if m["omnibox"].is_object() {
        note(&mut c, "Ses mots-clés dans la barre d'adresse ne marchent pas.");
    }
    if m["chrome_url_overrides"].is_object() {
        note(&mut c, "Elle ne peut pas remplacer la page Nouvel onglet de RustNgo.");
    }
    if m["devtools_page"].is_string() {
        note(&mut c, "Son onglet dans les outils de développement n'apparaît pas.");
    }
    c.level = if mv < 3 { "old" } else if c.issues.is_empty() { "ok" } else { "partial" }.to_string();
    let lname = name.to_lowercase();
    if let Some((_, _, text)) = OVERLAPS.iter().find(|(ids, words, _)| ids.contains(&id) || words.iter().any(|w| lname.contains(w))) {
        c.overlap = text.to_string();
    }
    c
}

/// Même analyse, en lisant le manifeste du dossier de l'extension (vide si illisible).
pub fn compat_of(inst: &Installed) -> Compat {
    let Ok(text) = std::fs::read_to_string(inst.dir.join("manifest.json")) else { return Compat::default() };
    let Ok(m) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else { return Compat::default() };
    let id = if inst.store_id.is_empty() { &inst.id } else { &inst.store_id };
    compat(&m, id, &inst.name)
}

/// Écrit la clé publique de l'éditeur dans le manifeste : WebView2 donne alors à l'extension son
/// identifiant de la boutique (certaines s'en servent, par exemple pour la connexion depuis leur site).
pub fn set_manifest_key(dir: &Path, key: &[u8]) -> Result<(), String> {
    let path = dir.join("manifest.json");
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut m: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    if m.get("key").is_some() {
        return Ok(());
    }
    m["key"] = Value::String(crate::util::b64_encode(key));
    std::fs::write(&path, serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Nom de dossier sûr pour une extension (identifiant, ou nom du dossier choisi).
pub fn folder_name(store: Store, id: &str) -> String {
    let base: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(40).collect();
    match store {
        Store::Folder => format!("dossier-{base}"),
        _ => base,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paquet_lance_par_une_boutique() {
        let id = "gighmmpiobklfepjocnamgkkbiglidom";
        assert!(is_crx_download("https://clients2.googleusercontent.com/crx/blobs/abc", r"C:\Users\pc\Downloads\gighmmpiobklfepjocnamgkkbiglidom_31979.crx"));
        assert_eq!(crx_download_id("https://clients2.googleusercontent.com/crx/blobs/abc", r"C:\Users\pc\Downloads\gighmmpiobklfepjocnamgkkbiglidom_31979.crx"), Some(id.to_string()));
        let u = format!("https://clients2.google.com/service/update2/crx?response=redirect&x=id%3D{id}%26uc");
        assert!(is_crx_download(&u, ""));
        assert_eq!(crx_download_id(&u, ""), Some(id.to_string()));
        let e = format!("https://edge.microsoft.com/extensionwebstorebase/v1/crx?response=redirect&x=id%3D{id}%26installsource%3Dondemand%26uc");
        assert_eq!(crx_download_id(&e, ""), Some(format!("https://microsoftedge.microsoft.com/addons/detail/x/{id}")));
        assert_eq!(store_id(&crx_download_id(&e, "").unwrap()), Some((Store::Edge, id.to_string())));
        assert!(!is_crx_download("https://example.com/setup.exe", r"C:\Downloads\setup.exe"));
    }

    #[test]
    fn liens_de_boutique() {
        let id = "ghmbeldphafepmbegfdlkpapadhbakde";
        assert_eq!(store_id(&format!("https://chromewebstore.google.com/detail/proton-pass-free-password/{id}")), Some((Store::Chrome, id.into())));
        assert_eq!(store_id(&format!("https://chrome.google.com/webstore/detail/proton-pass/{id}?hl=fr")), Some((Store::Chrome, id.into())));
        assert_eq!(store_id(&format!("https://microsoftedge.microsoft.com/addons/detail/video-speed-controller/{id}")), Some((Store::Edge, id.into())));
        assert_eq!(store_id(id), Some((Store::Chrome, id.into())));
        assert_eq!(store_id("https://example.com/detail/x/ghmbeldphafepmbegfdlkpapadhbakde"), None);
        assert_eq!(store_id("https://chromewebstore.google.com/category/extensions"), None);
        assert!(crx_url(Store::Chrome, id, "131.0.0.0").unwrap().contains("id%3Dghmbeldphafepmbegfdlkpapadhbakde"));
    }

    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (n, c) in files {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut w, c.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn paquet_crx3_decompresse() {
        let key = b"cle-publique-de-test".to_vec();
        let id = id_of_key(&key);
        assert!(is_id(&id));
        // en-tête : sha256_with_rsa { public_key } puis signed_header_data { crx_id }
        let mut proof = vec![0x0a, key.len() as u8];
        proof.extend(&key);
        let digest = key_digest(&key);
        let mut signed = vec![0x0a, 16];
        signed.extend(&digest[..16]);
        let mut header = vec![0x12, proof.len() as u8];
        header.extend(&proof);
        header.extend([0x82, 0xf1, 0x04, signed.len() as u8]); // champ 10000, type 2
        header.extend(&signed);
        let z = zip_of(&[
            ("manifest.json", r#"{"manifest_version":3,"name":"__MSG_nom__","version":"1.2","default_locale":"en","action":{"default_popup":"popup.html","default_icon":{"16":"i16.png","48":"i48.png"}},"options_ui":{"page":"opts.html"}}"#),
            ("_locales/en/messages.json", r#"{"NOM":{"message":"Vitesse vidéo"}}"#),
            ("_metadata/verified_contents.json", "{}"),
            ("../evasion.txt", "non"),
            ("popup.html", "<p>ok</p>"),
        ]);
        let mut crx = b"Cr24".to_vec();
        crx.extend(3u32.to_le_bytes());
        crx.extend((header.len() as u32).to_le_bytes());
        crx.extend(&header);
        crx.extend(&z);
        let (zip, k) = crx_parts(&crx).unwrap();
        assert_eq!(k.as_deref(), Some(&key[..]));
        let dir = std::env::temp_dir().join(format!("rustngo-ext-test-{}", std::process::id()));
        let n = unpack(zip, &dir).unwrap();
        assert_eq!(n, 3);
        assert!(!dir.join("_metadata").exists());
        assert!(!dir.parent().unwrap().join("evasion.txt").exists());
        let m = read_manifest(&dir).unwrap();
        assert_eq!((m.name.as_str(), m.version.as_str(), m.popup.as_str(), m.options.as_str(), m.icon.as_str()), ("Vitesse vidéo", "1.2", "popup.html", "opts.html", "i48.png"));
        set_manifest_key(&dir, &key).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(v["key"].as_str().map(|s| crate::util::b64_decode(s).unwrap()), Some(key.clone()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(crx_parts(b"pas un paquet").is_err());
    }

    #[test]
    fn compatibilite_estimee() {
        let j = |t: &str| serde_json::from_str::<Value>(t).unwrap();
        // uBlock Origin Lite : accès à tous les sites, raccourcis → compatible, doublon du bloqueur
        let c = compat(&j(r#"{"manifest_version":3,"name":"__MSG_extName__","permissions":["activeTab","declarativeNetRequest","scripting","storage"],"host_permissions":["<all_urls>"],"action":{},"commands":{"enter-zapper":{}}}"#), "ddkjiahejlhfcafbddmgiahcphecmpfh", "uBlock Origin Lite");
        assert_eq!(c.level, "ok");
        assert_eq!(c.notes.len(), 1);
        assert!(c.overlap.contains("bloqueur"));
        // Bitwarden : panneau latéral en plus de sa fenêtre, appli de bureau facultative → compatible avec remarques
        let c = compat(&j(r#"{"manifest_version":3,"permissions":["activeTab","contextMenus","sidePanel","tabs"],"optional_permissions":["nativeMessaging"],"host_permissions":["https://*/*","http://*/*"],"action":{}}"#), "nngceckbapebfimnlniiiahkandclblb", "Bitwarden");
        assert_eq!(c.level, "ok");
        assert_eq!(c.notes.len(), 3);
        assert!(c.overlap.is_empty());
        // gestionnaire relié à une appli de bureau : partiel
        let c = compat(&j(r#"{"manifest_version":3,"permissions":["nativeMessaging","storage"],"action":{}}"#), "", "KeePassXC-Browser");
        assert_eq!(c.level, "partial");
        // clic sur le bouton sans accès aux sites
        let c = compat(&j(r#"{"manifest_version":3,"permissions":["activeTab","scripting"],"action":{}}"#), "", "Capture");
        assert_eq!(c.level, "partial");
        assert!(c.issues[0].contains("activeTab"));
        // un script sur tous les sites suffit
        let c = compat(&j(r#"{"manifest_version":3,"permissions":["activeTab"],"content_scripts":[{"matches":["<all_urls>"],"js":["a.js"]}]}"#), "", "Outil");
        assert_eq!(c.level, "ok");
        // panneau latéral seul : partiel
        let c = compat(&j(r#"{"manifest_version":3,"side_panel":{"default_path":"p.html"}}"#), "", "Notes");
        assert_eq!(c.level, "partial");
        // ancien format et VPN
        let c = compat(&j(r#"{"manifest_version":2,"permissions":["proxy","webRequestBlocking"],"browser_action":{}}"#), "", "Super VPN");
        assert_eq!(c.level, "old");
        assert_eq!(c.issues.len(), 2);
        // doublons par le nom et par l'identifiant
        assert!(compat(&j(r#"{"manifest_version":3}"#), "eimadpbcbfnmbkopoojfekhnkhdbieeh", "x").overlap.contains("sombre"));
        assert!(compat(&j(r#"{"manifest_version":3}"#), "", "I still don't care about cookies").overlap.contains("cookies"));
        assert!(compat(&j(r#"{"manifest_version":3}"#), "", "Proton Pass").overlap.is_empty());
    }

}
