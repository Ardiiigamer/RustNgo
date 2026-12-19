//! Bloqueur de pubs : moteur de Brave (crate `adblock`) + listes EasyList & co.

use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::resources::{MimeType, PermissionMask, Resource, ResourceType};
use adblock::Engine;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

pub const BUILTIN: &str = include_str!("../assets/builtin-filters.txt");
pub const YOUTUBE_JS: &str = include_str!("../assets/youtube.js");
pub const SCRIPTLETS: &str = include_str!("../assets/scriptlets.js");
pub const ANTIPOPUP_JS: &str = include_str!("../assets/antipopup.js");
pub const GUARD_JS: &str = include_str!("../assets/guard.js");

/// Script installé à la création de chaque onglet (avant le premier chargement) :
/// garde anti-régies + anti-pop-up, désactivé si le bloqueur est coupé ou le site exclu.
pub fn early_script(adblock_on: bool, allowlist: &[String]) -> String {
    let allow: Vec<String> = allowlist.iter().map(|a| a.trim().trim_start_matches("www.").to_ascii_lowercase()).filter(|a| !a.is_empty() && !a.contains('*')).collect();
    let guard = GUARD_JS
        .replace("__RNG_OFF__", if adblock_on { "false" } else { "true" })
        .replace("__RNG_ALLOW__", &serde_json::to_string(&allow).unwrap_or_else(|_| "[]".into()));
    let popup = format!(
        "(()=>{{const A={};const h=location.hostname.replace(/^www\\./,'');if({}||A.some(a=>h===a||h.endsWith('.'+a)))return;\n{}\n}})();",
        serde_json::to_string(&allow).unwrap_or_else(|_| "[]".into()),
        if adblock_on { "false" } else { "true" },
        ANTIPOPUP_JS
    );
    format!("{guard}\n{popup}")
}

/// Domaines publicitaires connus pour les pop-ups (secours, en plus des règles `$popup` des listes).
const BUILTIN_POPUPS: &[&str] = &[
    "popads.net", "popcash.net", "propellerads.com", "onclickads.net", "adcash.com", "exoclick.com",
    "juicyads.com", "hilltopads.net", "clickadu.com", "adsterra.com", "a-ads.com", "popmyads.com",
    "galaksion.com", "monetag.com", "richpush.co", "pushame.com", "trafficstars.com", "admaven.com",
];

/// Lien typique des régies à pop-up / onglet forcé : « https://domaine-aleatoire.com/4/<32 hex>?psid=… »,
/// « /5/9009489 », « afu.php?zoneid= »…
pub fn looks_like_ad_link(url: &str) -> bool {
    let Some(rest) = url.split_once("://").map(|(_, r)| r) else { return false };
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    let path_only = path.split(['?', '#']).next().unwrap_or("");
    let query = path.split_once('?').map(|(_, q)| q.to_ascii_lowercase()).unwrap_or_default();
    let segs: Vec<&str> = path_only.trim_matches('/').split('/').collect();
    if segs.len() >= 2 && matches!(segs[0], "4" | "5" | "7" | "10" | "14") {
        let id = segs[1];
        let hex32 = id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
        let zone = (6..=9).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit());
        if hex32 || zone {
            return true;
        }
    }
    if query.contains("psid=") || query.contains("zoneid=") || query.contains("zone_id=") {
        return true;
    }
    path_only.ends_with("/afu.php") || path_only.ends_with("/ntfc.php")
}

/// Extrait les domaines des règles `||domaine^$popup` (sans restriction de site), non gérées par le moteur.
pub fn popup_domains(texts: &[String]) -> std::collections::HashSet<String> {
    let mut set: std::collections::HashSet<String> = BUILTIN_POPUPS.iter().map(|s| s.to_string()).collect();
    for text in texts {
        for line in text.lines() {
            let Some(rest) = line.strip_prefix("||") else { continue };
            let Some((pattern, opts)) = rest.split_once('$') else { continue };
            let host = pattern.trim_end_matches('^');
            if host.is_empty() || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') || !host.contains('.') {
                continue;
            }
            let opts: Vec<&str> = opts.split(',').collect();
            if opts.iter().any(|o| o.starts_with("domain=") || o.starts_with('~') || *o == "badfilter") {
                continue;
            }
            if opts.iter().any(|o| *o == "popup" || *o == "all") {
                set.insert(host.to_ascii_lowercase());
            }
        }
    }
    set
}

pub fn load_popups(dir: &Path) -> std::collections::HashSet<String> {
    let mut set = popup_domains(&[]);
    if let Ok(t) = fs::read_to_string(dir.join("popups.txt")) {
        set.extend(t.lines().filter(|l| !l.is_empty()).map(str::to_string));
    }
    set
}

pub fn is_popup_domain(set: &std::collections::HashSet<String>, host: &str) -> bool {
    let mut h = host;
    loop {
        if set.contains(h) {
            return true;
        }
        match h.find('.') {
            Some(i) if h[i + 1..].contains('.') => h = &h[i + 1..],
            _ => return false,
        }
    }
}

const GIF_1X1: &str = "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
const PNG_1X1: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

const ADSBYGOOGLE_JS: &str = r#"(function(){'use strict';
window.adsbygoogle={loaded:true,push:function(){}};
const init=()=>{const phs=document.querySelectorAll('.adsbygoogle');
for(let i=0;i<phs.length;i++){const id='aswift_'+i;if(document.getElementById(id))continue;
const fr=document.createElement('iframe');fr.id=id;fr.style.cssText='height:1px!important;max-height:1px!important;max-width:1px!important;width:1px!important;';
const cfr=document.createElement('iframe');cfr.id='google_ads_frame'+i;fr.appendChild(cfr);phs[i].appendChild(fr);}};
if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',init,{once:true});else init();})();"#;

const ANALYTICS_JS: &str = r#"(function(){'use strict';
const noop=function(){};const Tracker=function(){};const p=Tracker.prototype;p.get=noop;p.set=noop;p.send=noop;
const w=window;const name=w.GoogleAnalyticsObject||'ga';const queue=w[name];
const ga=function(){const n=arguments.length;if(n===0)return;const args=Array.from(arguments);const a=args[n-1];let fn;
if(a instanceof Object&&a.hitCallback instanceof Function)fn=a.hitCallback;else if(a instanceof Function)fn=()=>{a(ga.create());};
else{const i=args.indexOf('hitCallback');if(i!==-1&&args[i+1]instanceof Function)fn=args[i+1];}
if(fn instanceof Function){try{fn();}catch(e){}}};
ga.create=function(){return new Tracker();};ga.getByName=function(){return new Tracker();};ga.getAll=function(){return[new Tracker()];};ga.remove=noop;ga.loaded=true;w[name]=ga;
const dl=w.dataLayer;if(dl instanceof Object){if(dl.hide instanceof Object&&typeof dl.hide.end==='function'){dl.hide.end();dl.hide.end=noop;}
if(typeof dl.push==='function'){const cb=function(item){if(item instanceof Object&&typeof item.eventCallback==='function'){setTimeout(item.eventCallback,1);item.eventCallback=noop;}};
dl.push=new Proxy(dl.push,{apply(t,s,a){cb(a[0]);return Reflect.apply(t,s,a);}});if(Array.isArray(dl))dl.slice().forEach(cb);}}
if(queue instanceof Function&&Array.isArray(queue.q)){const q=queue.q.slice();queue.q.length=0;for(const e of q)ga(...e);}})();"#;

const GPT_JS: &str = r#"(function(){'use strict';
const f=function(){};const t=function(){return this;};const nul=function(){return null;};const arr=function(){return[];};const str=function(){return'';};
const Slot=function(){};let p=Slot.prototype;
['addService','clearCategoryExclusions','clearTargeting','defineSizeMapping','set','setCategoryExclusion','setClickUrl','setCollapseEmptyDiv','setConfig','setTargeting','updateTargetingFromMap','getSlotId'].forEach(k=>p[k]=t);
['getAdUnitPath','getAttributeKeys','getCategoryExclusions','getTargeting','getTargetingKeys'].forEach(k=>p[k]=arr);
p.get=nul;p.getResponseInformation=nul;p.getDomId=str;p.getSlotElementId=str;
const pub={};['addEventListener','removeEventListener','clearCategoryExclusions','clearTagForChildDirectedTreatment','clearTargeting','set','setCategoryExclusion','setCookieOptions','setForceSafeFrame','setLocation','setPrivacySettings','setPublisherProvidedId','setRequestNonPersonalizedAds','setSafeFrameConfig','setTagForChildDirectedTreatment','setTargeting','setVideoContent'].forEach(k=>pub[k]=t);
['clear','collapseEmptyDivs','disableInitialLoad','display','enableAsyncRendering','enableLazyLoad','enableSingleRequest','enableSyncRendering','enableVideoAds','refresh','setCentering','updateCorrelator'].forEach(k=>pub[k]=f);
['getAttributeKeys','getTargeting','getTargetingKeys','getSlots'].forEach(k=>pub[k]=arr);pub.get=nul;
pub.definePassback=pub.defineOutOfPagePassback=function(){return{display:f,get:nul,set:t,setClickUrl:t,setTagForChildDirectedTreatment:t,setTargeting:t,updateTargetingFromMap:t};};
const SMB=function(){this.m=[];};SMB.prototype.addSize=function(){this.m.push(Array.from(arguments));return this;};SMB.prototype.build=function(){return this.m;};
const gpt=window.googletag||{};const cmd=gpt.cmd||[];
gpt.apiReady=true;gpt.pubadsReady=true;gpt.cmd=[];gpt.cmd.push=function(a){try{a();}catch(e){}return 1;};
gpt.companionAds=function(){return{addEventListener:t,enableSyncLoading:f,setRefreshUnfilledSlots:f};};
gpt.content=function(){return{addEventListener:t,setContent:f};};
gpt.defineOutOfPageSlot=gpt.defineSlot=function(){return new Slot();};
gpt.destroySlots=f;gpt.disablePublisherConsole=f;gpt.display=f;gpt.enableServices=f;gpt.getVersion=str;
gpt.pubads=function(){return pub;};gpt.setAdIframeTitle=f;gpt.setConfig=f;gpt.sizeMapping=function(){return new SMB();};
window.googletag=gpt;while(cmd.length)gpt.cmd.push(cmd.shift());})();"#;

const APSTAG_JS: &str = r#"(function(){'use strict';window.apstag={fetchBids:function(a,b){if(b instanceof Function)setTimeout(()=>b([]),1);},init:function(){},setDisplayBids:function(){},targetingKeys:function(){return[];}};})();"#;

/// Scriptlets « trusted-… » (réécrire une réponse, le texte d'un script…) : réservés aux listes de
/// uBlock Origin, qui les écrit pour elles-mêmes ; une autre liste ou une règle personnelle ne peut pas s'en servir.
pub const TRUSTED: PermissionMask = PermissionMask::from_bits(0b1);

/// Listes autorisées à utiliser ces scriptlets (fichiers de LISTS).
pub fn is_trusted_list(name: &str) -> bool {
    name.starts_with("ublock-")
}

fn res(names: &[&str], mime: MimeType, content_b64: String, deps: Vec<String>) -> Resource {
    Resource {
        name: names[0].to_string(),
        aliases: names[1..].iter().map(|s| s.to_string()).collect(),
        kind: ResourceType::Mime(mime),
        content: content_b64,
        dependencies: deps,
        permission: if names[0].starts_with("trusted-") { TRUSTED } else { Default::default() },
    }
}

/// Ressources de remplacement (« redirect ») et scriptlets anti-anti-bloqueur.
pub fn resources() -> Vec<Resource> {
    use crate::util::b64_encode as b64;
    let js = MimeType::ApplicationJavascript;
    let mut out = vec![
        res(&["noop.js", "noopjs", "abp-resource:blank-js"], js.clone(), b64(b"(function(){'use strict';})();"), vec![]),
        res(&["noop.txt", "nooptext"], MimeType::TextPlain, String::new(), vec![]),
        res(&["noop.css", "noopcss"], MimeType::TextCss, String::new(), vec![]),
        res(&["noop.json", "noopjson"], MimeType::ApplicationJson, b64(b"{}"), vec![]),
        res(&["noop.html", "noopframe", "abp-resource:blank-html"], MimeType::TextHtml, b64(b"<!DOCTYPE html><html><head></head><body></body></html>"), vec![]),
        res(&["noop-vmap1.xml", "noop-vmap1.0.xml", "noopvmap-1.0"], MimeType::TextXml, b64(br#"<vmap:VMAP xmlns:vmap="http://www.iab.net/videosuite/vmap" version="1.0"></vmap:VMAP>"#), vec![]),
        res(&["1x1.gif", "1x1-transparent.gif", "abp-resource:blank-gif"], MimeType::ImageGif, GIF_1X1.into(), vec![]),
        res(&["2x2.png", "2x2-transparent.png", "3x2.png", "3x2-transparent.png", "32x32.png", "32x32-transparent.png", "abp-resource:1x1-transparent-png"], MimeType::ImagePng, PNG_1X1.into(), vec![]),
        res(&["googlesyndication_adsbygoogle.js", "googlesyndication.com/adsbygoogle.js", "googlesyndication-adsbygoogle"], js.clone(), b64(ADSBYGOOGLE_JS.as_bytes()), vec![]),
        res(&["google-analytics_analytics.js", "google-analytics.com/analytics.js", "googletagmanager_gtm.js", "googletagmanager.com/gtm.js", "google-analytics_ga.js", "google-analytics.com/ga.js"], js.clone(), b64(ANALYTICS_JS.as_bytes()), vec![]),
        res(&["googletagservices_gpt.js", "googletagservices.com/gpt.js", "googletagservices-gpt"], js.clone(), b64(GPT_JS.as_bytes()), vec![]),
        res(&["amazon_apstag.js", "amazon-adsystem.com/aax2/apstag.js"], js.clone(), b64(APSTAG_JS.as_bytes()), vec![]),
        res(&["doubleclick_instream_ad_status.js", "doubleclick.net/instream/ad_status.js"], js.clone(), b64(b"window.google_ad_status = 1;"), vec![]),
    ];
    // Scriptlets : blocs « /// nom alias… » dans assets/scriptlets.js
    let mut blocks: Vec<(Vec<&str>, String)> = vec![];
    for line in SCRIPTLETS.lines() {
        if let Some(header) = line.strip_prefix("/// ") {
            blocks.push((header.split_whitespace().collect(), String::new()));
        } else if let Some((_, body)) = blocks.last_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    for (names, body) in blocks {
        if names.is_empty() {
            continue;
        }
        if names[0].ends_with(".fn") {
            out.push(res(&names, MimeType::FnJavascript, b64(body.as_bytes()), vec![]));
        } else {
            out.push(res(&names, js.clone(), b64(body.as_bytes()), vec!["rng-helpers.fn".into()]));
        }
    }
    out
}

/// Décision du bloqueur pour une requête.
#[derive(Debug, PartialEq)]
pub enum Decision {
    Allow,
    Block,
    /// Remplacer la réponse par une ressource neutre (URL data:)
    Redirect(String),
}

/// Listes téléchargées (nom de fichier, URL, liste « bandeaux cookies »).
pub const LISTS: &[(&str, &str, bool)] = &[
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt", false),
    ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt", false),
    ("liste_fr.txt", "https://easylist-downloads.adblockplus.org/liste_fr.txt", false),
    ("ublock-filters.txt", "https://ublockorigin.github.io/uAssets/filters/filters.txt", false),
    ("ublock-unbreak.txt", "https://ublockorigin.github.io/uAssets/filters/unbreak.txt", false),
    ("ublock-quick-fixes.txt", "https://ublockorigin.github.io/uAssets/filters/quick-fixes.txt", false),
    ("cookie-monster.txt", "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt", true),
    ("ublock-cookies.txt", "https://ublockorigin.github.io/uAssets/filters/annoyances-cookies.txt", true),
];

/// Moteur compilé en cache. « v2 » : les listes de uBlock Origin y ont le droit aux scriptlets « trusted-… »
/// (un ancien cache, compilé sans ce droit, est refait à partir des listes gardées sur le disque).
fn engine_file(dir: &Path, cookies: bool) -> std::path::PathBuf {
    dir.join(if cookies { "engine-cookies-v2.bin" } else { "engine-v2.bin" })
}

/// Listes rafraîchies chaque jour : les correctifs de uBlock Origin pour YouTube changent souvent.
pub const UPDATE_EVERY_DAYS: u64 = 1;

pub fn build_engine(texts: &[String]) -> Engine {
    build_engine_with(texts, &[])
}

/// `trusted[i]` : la liste `texts[i]` peut utiliser les scriptlets « trusted-… ».
pub fn build_engine_with(texts: &[String], trusted: &[bool]) -> Engine {
    let mut set = FilterSet::new(false);
    for (i, t) in texts.iter().enumerate() {
        let permissions = if trusted.get(i).copied().unwrap_or(false) { TRUSTED } else { PermissionMask::default() };
        set.add_filter_list(t.clone(), ParseOptions { permissions, ..ParseOptions::default() });
    }
    let mut engine = Engine::new_with_filter_set(set);
    engine.use_resources(resources());
    engine
}

pub fn builtin_engine() -> Engine {
    build_engine(&[BUILTIN.to_string()])
}

pub fn decide(engine: &Engine, url: &str, source_url: &str, request_type: &str) -> Decision {
    if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("ws")) {
        return Decision::Allow;
    }
    let Ok(req) = Request::new(url, source_url, request_type, "GET") else {
        return Decision::Allow;
    };
    let r = engine.check_network_request(&req);
    if !r.should_block() {
        return Decision::Allow;
    }
    match r.redirect {
        Some(data) => Decision::Redirect(data),
        None => Decision::Block,
    }
}

/// Vrai si la requête doit être bloquée (ou remplacée).
pub fn should_block(engine: &Engine, url: &str, source_url: &str, request_type: &str) -> bool {
    decide(engine, url, source_url, request_type) != Decision::Allow
}

/// Message d'erreur du lecteur YouTube : vrai mur anti-bloqueur, contrôle anti-robot, ou autre chose.
/// YouTube met le même lien d'aide sous ces messages : seul le texte les distingue.
pub fn youtube_wall_kind(text: &str) -> &'static str {
    let t = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    if has(&["not a bot", "pas un robot", "robot", " bot", "bot.", "confirmer que vous", "sign in to confirm", "connectez-vous pour confirmer", "机器人", "bot olmad"]) {
        "robot"
    } else if has(&["bloqueur", "ad blocker", "ad-blocker", "adblock", "ad block", "publicités ne sont pas", "广告拦截", "reklam engelleyic"]) {
        "bloqueur"
    } else {
        "autre"
    }
}

/// Scriptlets à injecter avant les scripts de la page (anti-anti-bloqueur).
/// Le script ne s'exécute que si la page appartient bien à l'hôte prévu.
pub fn scriptlets_for(engine: &Engine, url: &str) -> Option<String> {
    let res = engine.url_cosmetic_resources(url);
    if res.injected_script.trim().is_empty() {
        return None;
    }
    let host = serde_json::to_string(&crate::util::host_of(url)).ok()?;
    // une seule fois par document et par site : une page qui recevrait deux fois les mêmes
    // scriptlets empilerait deux couches de chaque fonction remplacée
    Some(format!(
        "(function(){{const h=location.hostname.replace(/^www\\./,'');const e={host};if(h!==e&&!h.endsWith('.'+e))return;const k=Symbol.for('rng.scriptlets');const d=window[k]||(()=>{{const o={{}};try{{Object.defineProperty(window,k,{{value:o}});}}catch(x){{}}return o;}})();if(d[e])return;d[e]=1;\n{}\n}})();",
        res.injected_script
    ))
}

/// Règles propres au site d'un lecteur vidéo en iframe : correctifs (scriptlets) et éléments
/// à masquer, exécutés seulement dans les cadres de ce site (le script est ajouté à tout l'onglet).
pub fn frame_script(engine: &Engine, url: &str) -> Option<String> {
    let scriptlets = scriptlets_for(engine, url);
    let cosmetic = cosmetic_script(engine, url).map(|css| {
        let host = serde_json::to_string(&crate::util::host_of(url)).unwrap_or_else(|_| "\"\"".into());
        format!(
            "(function(){{const h=location.hostname.replace(/^www\\./,'');const e={host};if(h!==e&&!h.endsWith('.'+e))return;const go=()=>{css};if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',go);else go();}})();"
        )
    });
    match (scriptlets, cosmetic) {
        (None, None) => None,
        (a, b) => Some(format!("{}\n{}", a.unwrap_or_default(), b.unwrap_or_default())),
    }
}

/// Script qui ajoute une feuille de style masquant les emplacements publicitaires de la page.
pub fn cosmetic_script(engine: &Engine, url: &str) -> Option<String> {
    let res = engine.url_cosmetic_resources(url);
    let selectors: Vec<&String> = res
        .hide_selectors
        .iter()
        .filter(|s| !s.contains('{') && !s.contains('}') && !s.contains("</"))
        .collect();
    if selectors.is_empty() {
        return None;
    }
    let mut css = String::new();
    for chunk in selectors.chunks(200) {
        let list: Vec<&str> = chunk.iter().map(|s| s.as_str()).collect();
        css.push_str(&list.join(",\n"));
        css.push_str("{display:none!important}\n");
    }
    let css_js = serde_json::to_string(&css).ok()?;
    Some(format!(
        "(()=>{{try{{const s=document.createElement('style');s.id='rustngo-cosmetic';s.textContent={css_js};(document.head||document.documentElement).appendChild(s);}}catch(e){{}}}})();"
    ))
}

fn file_age(path: &Path) -> Option<Duration> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    SystemTime::now().duration_since(modified).ok()
}

pub fn lists_need_update(dir: &Path, cookies: bool) -> bool {
    match file_age(&engine_file(dir, cookies)) {
        Some(age) => age > Duration::from_secs(UPDATE_EVERY_DAYS * 86_400),
        None => true,
    }
}

/// Charge le moteur compilé en cache (démarrage quasi instantané).
pub fn load_cached(dir: &Path, cookies: bool) -> Option<Engine> {
    let bytes = fs::read(engine_file(dir, cookies)).ok()?;
    let mut engine = Engine::default();
    engine.deserialize(&bytes).ok()?;
    engine.use_resources(resources());
    Some(engine)
}

pub struct UpdateResult {
    pub engine: Option<Engine>,
    pub lists_ok: usize,
    pub rules_bytes: usize,
}

/// Télécharge les listes (via `fetch`), reconstruit le moteur et le met en cache.
/// Si une liste ne se télécharge pas, l'ancienne copie locale est réutilisée.
/// `fetch` = None : reconstruit seulement à partir des copies locales.
/// `user_rules` : règles ajoutées par l'utilisateur (jamais mises en cache).
pub fn update(dir: &Path, fetch: Option<&dyn Fn(&str, &Path) -> bool>, cookies: bool) -> UpdateResult {
    update_with(dir, fetch, cookies, "")
}

pub fn update_with(dir: &Path, fetch: Option<&dyn Fn(&str, &Path) -> bool>, cookies: bool, user_rules: &str) -> UpdateResult {
    let _ = fs::create_dir_all(dir);
    for old in ["engine.bin", "engine-cookies.bin"] {
        let _ = fs::remove_file(dir.join(old));
    }
    let mut texts = vec![BUILTIN.to_string()];
    let mut trusted = vec![false];
    let mut ok = 0;
    for (name, url, is_cookie_list) in LISTS {
        if *is_cookie_list && !cookies {
            continue;
        }
        let path = dir.join(name);
        let tmp = dir.join(format!("{name}.part"));
        if fetch.map(|f| f(url, &tmp)).unwrap_or(false) {
            let valid = fs::read_to_string(&tmp).map(|t| t.len() > 1000 && !t.trim_start().starts_with('<')).unwrap_or(false);
            if valid {
                let _ = fs::rename(&tmp, &path);
                ok += 1;
            }
        }
        let _ = fs::remove_file(&tmp);
        if let Ok(t) = fs::read_to_string(&path) {
            texts.push(t);
            trusted.push(is_trusted_list(name));
        }
    }
    let rules_bytes = texts.iter().map(|t| t.len()).sum();
    if texts.len() == 1 && user_rules.is_empty() {
        return UpdateResult { engine: None, lists_ok: 0, rules_bytes };
    }
    if user_rules.is_empty() {
        let engine = build_engine_with(&texts, &trusted);
        let _ = fs::write(engine_file(dir, cookies), engine.serialize());
        let popups: Vec<String> = popup_domains(&texts).into_iter().collect();
        let _ = fs::write(dir.join("popups.txt"), popups.join("\n"));
        return UpdateResult { engine: Some(engine), lists_ok: ok, rules_bytes };
    }
    // Avec des règles personnelles : on met quand même en cache la version sans elles.
    let base = build_engine_with(&texts, &trusted);
    let _ = fs::write(engine_file(dir, cookies), base.serialize());
    drop(base);
    texts.push(user_rules.to_string());
    trusted.push(false);
    let engine = build_engine_with(&texts, &trusted);
    let popups: Vec<String> = popup_domains(&texts).into_iter().collect();
    let _ = fs::write(dir.join("popups.txt"), popups.join("\n"));
    UpdateResult { engine: Some(engine), lists_ok: ok, rules_bytes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scriptlets_de_confiance_reserves_a_ublock() {
        let trusted = "example.com##+js(trusted-rpfr, '\"adPlacements\"', '\"no_ads\"', player?)\nexample.com##+js(rpnt, script, /serverContract/, x)".to_string();
        let other = "example.org##+js(trusted-rpfr, a, b)\nexample.org##+js(json-prune-fetch-response, adSlots, , propsToMatch, /player/)".to_string();
        let e = build_engine_with(&[trusted, other], &[true, false]);
        let com = scriptlets_for(&e, "https://www.example.com/watch").unwrap_or_default();
        assert!(com.contains("replaceFetchResponse(") && com.contains("\"\\\"adPlacements\\\"\""), "{com}");
        assert!(com.contains("replaceNodeText("));
        let org = scriptlets_for(&e, "https://www.example.org/").unwrap_or_default();
        assert!(!org.contains("replaceFetchResponse("), "liste ordinaire : pas de scriptlet de confiance");
        assert!(org.contains("jsonPruneFetchResponse("));
    }

    #[test]
    fn builtin_blocks_ads_not_content() {
        let e = builtin_engine();
        assert!(should_block(&e, "https://securepubads.g.doubleclick.net/tag/js/gpt.js", "https://www.lemonde.fr/", "script"));
        assert!(should_block(&e, "https://www.youtube.com/pagead/viewthroughconversion/1", "https://www.youtube.com/", "xmlhttprequest"));
        assert!(!should_block(&e, "https://www.lemonde.fr/article.html", "https://www.lemonde.fr/", "document"));
        assert!(!should_block(&e, "https://i.ytimg.com/vi/x/hq.jpg", "https://www.youtube.com/", "image"));
        let js = cosmetic_script(&e, "https://www.lemonde.fr/").unwrap();
        assert!(js.contains("adsbygoogle"));
    }

    #[test]
    fn popups() {
        let set = popup_domains(&["||pop.example^$popup\n||ads.example^$popup,third-party\n||site.fr^$popup,domain=x.fr\n||all.example^$all\n||img.example^$image".to_string()]);
        assert!(is_popup_domain(&set, "pop.example"));
        assert!(is_popup_domain(&set, "a.b.ads.example"));
        assert!(is_popup_domain(&set, "all.example"));
        assert!(is_popup_domain(&set, "popads.net"));
        assert!(!is_popup_domain(&set, "site.fr"));
        assert!(!is_popup_domain(&set, "img.example"));
        assert!(!is_popup_domain(&set, "example"));
    }

    #[test]
    fn anti_adblock_scriptlets_and_redirects() {
        let rules = [
            "exemple.fr##+js(set, canRunAds, true)",
            "exemple.fr##+js(aopr, detectAdBlock)",
            "exemple.fr##+js(nostif, adblock, 2000)",
            "exemple.fr##+js(nofab)",
            "youtube.com##+js(json-prune, playerResponse.adPlacements playerResponse.adSlots)",
            "||pagead2.googlesyndication.com/pagead/js/adsbygoogle.js$script,redirect=googlesyndication_adsbygoogle.js",
            "||exemple.fr/ads.js$script,redirect=noopjs",
        ]
        .join("\n");
        let e = build_engine(&[rules]);
        let s = scriptlets_for(&e, "https://www.exemple.fr/article").expect("scriptlets");
        for f in ["setConstant(", "abortOnPropertyRead(", "preventSetTimeout(", "nofab(", "function rngPattern"] {
            assert!(s.contains(f), "manque {f}");
        }
        assert!(scriptlets_for(&e, "https://autre.fr/").is_none());
        assert!(scriptlets_for(&e, "https://www.youtube.com/watch?v=x").unwrap().contains("jsonPrune("));
        match decide(&e, "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js", "https://www.exemple.fr/", "script") {
            Decision::Redirect(d) => {
                let (mime, body) = crate::util::decode_data_url(&d).unwrap();
                assert_eq!(mime, "application/javascript");
                assert!(String::from_utf8(body).unwrap().contains("adsbygoogle"));
            }
            other => panic!("attendu Redirect, obtenu {other:?}"),
        }
        assert!(matches!(decide(&e, "https://exemple.fr/ads.js", "https://exemple.fr/", "script"), Decision::Redirect(_)));
        // Le script injecté doit être du JavaScript valide : on l'écrit pour une vérification avec node.
        let _ = fs::write(std::env::temp_dir().join("rustngo-scriptlets-test.js"), &s);
    }

    #[test]
    fn update_with_fake_fetch_and_cache() {
        let dir = std::env::temp_dir().join(format!("rustngo-filters-{}", crate::util::now_ms()));
        let fetch = |url: &str, dest: &Path| {
            if url.contains("easylist.txt") {
                let mut t = String::from("[Adblock Plus 2.0]\n||ads.example.com^\n");
                t.push_str(&"! padding\n".repeat(200));
                fs::write(dest, t).is_ok()
            } else {
                false
            }
        };
        let r = update(&dir, Some(&fetch), false);
        assert_eq!(r.lists_ok, 1);
        let e = r.engine.unwrap();
        assert!(should_block(&e, "https://ads.example.com/x.js", "https://site.fr/", "script"));
        let cached = load_cached(&dir, false).expect("cache");
        assert!(should_block(&cached, "https://ads.example.com/x.js", "https://site.fr/", "script"));
        assert!(should_block(&cached, "https://doubleclick.net/x", "https://site.fr/", "script"));
        assert!(!lists_need_update(&dir, false));
        assert!(lists_need_update(&dir, true));
        assert!(update(&dir, None, true).engine.is_some(), "reconstruction hors ligne");
        let _ = fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod more_tests {
    use super::*;

    #[test]
    fn user_rules_and_monetag() {
        let e = builtin_engine();
        assert!(should_block(&e, "https://paupsoborofoow.net/tag.min.js", "https://streaming.example/", "script"));
        assert!(!should_block(&e, "https://cdn.jsdelivr.net/npm/x/tag.min.js", "https://site.fr/", "script"));
        let dir = std::env::temp_dir().join(format!("rustngo-user-{}", crate::util::now_ms()));
        let r = update_with(&dir, None, false, "||pub.exemple.org^$third-party");
        let e = r.engine.expect("moteur avec règles perso");
        assert!(should_block(&e, "https://pub.exemple.org/a.js", "https://site.fr/", "script"));
        let _ = fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod early_tests {
    #[test]
    fn early_script_builds() {
        let js = super::early_script(true, &["exemple.fr".into(), "*bad*".into()]);
        assert!(js.contains("\"exemple.fr\"") && !js.contains("*bad*") && js.contains("__rngPopup"));
        let _ = std::fs::write(std::env::temp_dir().join("rustngo-early.js"), js);
    }
}

// ------------------------------------------------------------------ Filtre réseau (PAC)

/// Domaines bloqués en entier par les listes (« ||domaine^ » sans restriction de type),
/// ceux qu'on peut couper dès la connexion, sans regarder l'adresse complète.
pub fn blocked_hosts(texts: &[String]) -> Vec<String> {
    use std::collections::BTreeSet;
    let mut set: BTreeSet<String> = BTreeSet::new();
    for t in texts {
        for line in t.lines() {
            let l = line.trim();
            let (neg, l) = match l.strip_prefix("@@") {
                Some(r) => (true, r),
                None => (false, l),
            };
            let Some(rest) = l.strip_prefix("||") else { continue };
            if neg {
                // Les exceptions sont jugées par le moteur complet dans le filtre local.
                continue;
            }
            let (pat, opts) = match rest.split_once('$') {
                Some((p, o)) => (p, o),
                None => (rest, ""),
            };
            let Some(host) = pat.strip_suffix('^').or_else(|| pat.strip_suffix("^|")) else { continue };
            if host.is_empty() || !host.contains('.') || host.starts_with('.') || host.ends_with('.') {
                continue;
            }
            if !host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-') {
                continue;
            }
            let ok = opts.is_empty()
                || opts.split(',').all(|o| matches!(o.trim(), "third-party" | "3p" | "important" | "all"));
            if ok {
                set.insert(host.to_string());
            }
        }
    }
    // retire les sous-domaines déjà couverts par leur parent, et les exceptions
    let mut out = Vec::with_capacity(set.len());
    for h in &set {
        let mut covered = false;
        let mut cur = h.as_str();
        while let Some(i) = cur.find('.') {
            cur = &cur[i + 1..];
            if cur.contains('.') && set.contains(cur) {
                covered = true;
                break;
            }
        }
        if !covered {
            out.push(h.clone());
        }
    }
    out
}

/// Lit les listes en cache (+ règles intégrées et personnelles) et renvoie les domaines à couper.
/// Linux (WebKitGTK) : règles de blocage au format WebKit (« content blockers »), tirées des
/// mêmes listes que le moteur de RustNgo. Seules les règles réseau sont gardées (le masquage des
/// emplacements reste fait par le script de RustNgo). Renvoie le JSON et le nombre de règles.
#[cfg(target_os = "linux")]
pub fn webkit_rules(dir: &Path, cookies: bool, user_rules: &str) -> (String, usize) {
    use adblock::content_blocking::{CbRule, CbType};
    let mut texts = vec![BUILTIN.to_string(), user_rules.to_string()];
    for (name, _, is_cookie) in LISTS {
        if *is_cookie && !cookies {
            continue;
        }
        if let Ok(t) = fs::read_to_string(dir.join(name)) {
            texts.push(t);
        }
    }
    let mut set = FilterSet::new(true);
    for t in texts {
        let _ = set.add_filter_list(t, ParseOptions::default());
    }
    let (rules, _) = set.into_content_blocking().unwrap_or_default();
    // WebKit accepte au plus 150 000 règles : les exceptions (fin de liste) sont toujours gardées
    const MAX: usize = 150_000;
    let (ignore, block): (Vec<CbRule>, Vec<CbRule>) =
        rules.into_iter().filter(|r| !matches!(r.action.typ, CbType::CssDisplayNone)).partition(|r| matches!(r.action.typ, CbType::IgnorePreviousRules));
    let room = MAX.saturating_sub(ignore.len());
    let mut out: Vec<CbRule> = block.into_iter().take(room).collect();
    out.extend(ignore.into_iter().take(MAX));
    let n = out.len();
    (serde_json::to_string(&out).unwrap_or_else(|_| "[]".into()), n)
}

pub fn blocked_hosts_from_dir(dir: &Path, cookies: bool, user_rules: &str) -> Vec<String> {
    let mut texts = vec![BUILTIN.to_string(), user_rules.to_string()];
    for (name, _, is_cookie) in LISTS {
        if *is_cookie && !cookies {
            continue;
        }
        if let Ok(t) = fs::read_to_string(dir.join(name)) {
            texts.push(t);
        }
    }
    blocked_hosts(&texts)
}

pub const BLOOM_BITS: u32 = 1 << 21; // 256 Ko : < 0,1 % de faux positifs pour 100 000 domaines
const BLOOM_K: u32 = 8;

fn bloom_hashes(s: &str) -> (u32, u32) {
    let mut h1: u32 = 0x811C_9DC5;
    for b in s.bytes() {
        h1 ^= b as u32;
        h1 = h1.wrapping_mul(16_777_619);
    }
    let mut h2 = (h1 ^ (h1 >> 16)).wrapping_mul(0x045D_9F3B);
    h2 = (h2 ^ (h2 >> 16)) | 1;
    (h1, h2)
}

/// Filtre de Bloom des domaines à couper (compact : tient dans le script PAC quelle que soit la taille des listes).
pub fn bloom(hosts: &[String]) -> Vec<u8> {
    let mut bits = vec![0u8; (BLOOM_BITS / 8) as usize];
    let mask = BLOOM_BITS - 1;
    for h in hosts {
        let (h1, h2) = bloom_hashes(h);
        for i in 0..BLOOM_K {
            let idx = h1.wrapping_add(i.wrapping_mul(h2)) & mask;
            bits[(idx >> 3) as usize] |= 1 << (idx & 7);
        }
    }
    bits
}

pub fn bloom_has(bits: &[u8], host: &str) -> bool {
    let mask = BLOOM_BITS - 1;
    let (h1, h2) = bloom_hashes(host);
    (0..BLOOM_K).all(|i| {
        let idx = h1.wrapping_add(i.wrapping_mul(h2)) & mask;
        bits[(idx >> 3) as usize] & (1 << (idx & 7)) != 0
    })
}

/// Script PAC : les domaines publicitaires (et de rares faux positifs) passent par le filtre local,
/// qui tranche avec le moteur complet ; tout le reste va en direct, sans aucun intermédiaire.
pub fn pac_script(hosts: &[String], port: u16) -> String {
    let b64 = crate::util::b64_encode(&bloom(hosts));
    format!(
        r#"var M={mask},K={k},P="PROXY 127.0.0.1:{port}",D="DIRECT",Z=(function(s){{var a="ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/",m={{}},i,j=0,o=new Uint8Array(Math.floor(s.length*3/4)),n=0,v=0,c=0;for(i=0;i<64;i++)m[a.charAt(i)]=i;for(i=0;i<s.length;i++){{var x=m[s.charAt(i)];if(x===undefined)continue;v=(v<<6)|x;c+=6;if(c>=8){{c-=8;o[n++]=(v>>c)&255;}}}}return o;}})("{b64}");
function H(s){{var h1=0x811C9DC5,i;for(i=0;i<s.length;i++){{h1^=s.charCodeAt(i)&255;h1=Math.imul(h1,16777619)>>>0;}}var h2=Math.imul(h1^(h1>>>16),0x045D9F3B)>>>0;h2=((h2^(h2>>>16))|1)>>>0;for(i=0;i<K;i++){{var x=((h1+Math.imul(i,h2))>>>0)&M;if(!(Z[x>>>3]&(1<<(x&7))))return false;}}return true;}}
function FindProxyForURL(u,h){{h=(h||"").toLowerCase();if(h.indexOf(".")<0)return D;for(;;){{if(H(h))return P;var i=h.indexOf(".");h=h.substring(i+1);if(h.indexOf(".")<0)return D;}}}}
"#,
        mask = BLOOM_BITS - 1,
        k = BLOOM_K,
    )
}

#[cfg(test)]
mod adlink_tests {
    use super::looks_like_ad_link as ad;

    #[test]
    fn ad_links() {
        assert!(ad("https://untiedsleepoffattorney.com/4/7f5f353efe7a67cced3b879729387124?psid=36312"));
        assert!(ad("https://untiedsleepoffattorney.com/10/7f5f353efe7a67cced3b879729387124?psid=36312"));
        assert!(ad("https://luugy.com/5/9009489/?oo=1"));
        assert!(ad("https://phruk.org/14/0ed591400877d316744c6353cd338f08"));
        assert!(ad("https://x.example/afu.php?zoneid=123"));
        assert!(!ad("https://accounts.google.com/o/oauth2/auth?client_id=1"));
        assert!(!ad("https://www.youtube.com/watch?v=ob-coVHDxi0"));
        assert!(!ad("https://api.themoviedb.org/4/list/1"));
        assert!(!ad("https://www.paypal.com/checkoutnow?token=EC-123"));
    }
}

#[cfg(test)]
mod pac_tests {
    use super::*;

    #[test]
    fn hosts_parse() {
        let t = "||ads.example.com^\n||example.com^$third-party\n||cdn.x.org^$script\n@@||ok.net^\n||ok.net^\n||sub.example.com^\n||popup.biz^$popup\n";
        let h = blocked_hosts(&[t.to_string()]);
        assert_eq!(h, vec!["example.com".to_string(), "ok.net".to_string()]);
    }

    #[test]
    fn real_lists_pac() {
        let dir = std::env::temp_dir().join("rustngo-lists");
        if !dir.join("easylist.txt").exists() {
            return;
        }
        let hosts = blocked_hosts_from_dir(&dir, false, "");
        let pac = pac_script(&hosts, 47321);
        eprintln!("{} domaines, PAC {} octets", hosts.len(), pac.len());
        for must_not in ["google.com", "youtube.com", "googlevideo.com", "gstatic.com", "ytimg.com", "googleapis.com", "cloudflare.com", "jsdelivr.net", "voe.sx", "facebook.com", "twitch.tv"] {
            assert!(!hosts.iter().any(|h| h == must_not), "{must_not} ne doit pas être coupé");
        }
        let _ = fs::write(std::env::temp_dir().join("rustngo.pac"), &pac);
        assert!(pac.len() < 1_000_000);
        let bits = bloom(&hosts);
        let fp = (0..20000).filter(|i| bloom_has(&bits, &format!("site-{i}.example-ok.org"))).count();
        eprintln!("faux positifs : {fp}/20000");
        assert!(hosts.iter().take(500).all(|h| bloom_has(&bits, h)));
        let sample: Vec<&String> = hosts.iter().step_by(997).collect();
        let _ = fs::write(std::env::temp_dir().join("rustngo-pac-sample.txt"), sample.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
    }
}

#[cfg(test)]
mod uqload_tests {
    use super::*;

    #[test]
    fn uqload_rules() {
        let e = builtin_engine();
        let check = |url: &str, src: &str, ty: &str| should_block(&e, url, src, ty);
        // script de pub du lecteur bloqué, le lecteur et la vidéo passent
        assert!(check("https://uqload.cx/js2/a1b2c3.js", "https://uqload.cx/embed-abc.html", "script"));
        assert!(!check("https://uqload.cx/player/jw8/jwplayer.js", "https://uqload.cx/embed-abc.html", "script"));
        assert!(!check("https://m71.uqload.cx/3rfkx/v.mp4", "https://uqload.cx/embed-abc.html", "media"));
        assert!(!check("https://uqload.cx/embed-abc.html", "https://papadustream.example/film", "sub_frame"));
        // le site entier n'est jamais coupé par le filtre réseau
        let hosts = blocked_hosts(&[include_str!("../assets/builtin-filters.txt").to_string()]);
        assert!(!hosts.iter().any(|h| h.contains("uqload")));
    }

    #[test]
    fn mur_youtube_ou_controle_robot() {
        // 0.9.0 sur Windows : l'avis « YouTube a repéré le bloqueur » s'affichait sur le contrôle anti-robot
        assert_eq!(youtube_wall_kind("Sign in to confirm you’re not a bot\nThis helps protect our community. Learn more"), "robot");
        assert_eq!(youtube_wall_kind("Connectez-vous pour confirmer que vous n'êtes pas un robot"), "robot");
        assert_eq!(youtube_wall_kind("Ad blockers are not allowed on YouTube\nIt looks like you may be using an ad blocker."), "bloqueur");
        assert_eq!(youtube_wall_kind("Les bloqueurs de publicités ne sont pas autorisés sur YouTube"), "bloqueur");
        assert_eq!(youtube_wall_kind("Cette vidéo n'est pas disponible"), "autre");
    }

}
