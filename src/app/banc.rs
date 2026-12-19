//! Banc d'essai : `RustNgo --banc sites.json [--banc autres.json] [--sortie dossier]`.
//!
//! Profil neuf, chaque site ouvert deux fois (bloqueur activé, puis coupé). Pour chaque passage :
//! temps de chargement, page blanche, erreurs JavaScript, requêtes vues et bloquées, pubs encore
//! visibles, mur anti-bloqueur, captcha, temps passé dans les scripts, capture d'écran.
//! Sortie : `rapport.json` et `rapport.html` (captures dans `captures/`), puis RustNgo se ferme.
//! Un captcha ou un site injoignable donne « non concluant », jamais « cassé ».

use super::{debug_log, wv2, App, Ev, Timer};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
#[cfg(target_os = "linux")]
use wry::WebViewExtUnix;
#[cfg(windows)]
use wry::WebViewExtWindows;

/// Délai maximal de chargement d'une page.
const LOAD_TIMEOUT: Duration = Duration::from_secs(30);
/// Attente après le chargement : pubs tardives, murs anti-bloqueur, lecteurs vidéo.
const SETTLE: Duration = Duration::from_secs(6);
/// Attente maximale des listes de filtres au premier démarrage (profil neuf).
const LISTS_TIMEOUT: Duration = Duration::from_secs(120);
/// Rythme de surveillance.
const TICK: Duration = Duration::from_millis(400);

/// Mis dans chaque page avant ses propres scripts : erreurs JavaScript, tâches longues,
/// et aucune boîte de dialogue qui bloquerait le banc.
pub const INIT_JS: &str = r#"(()=>{if(window.__rngBanc)return;const B=window.__rngBanc={errors:[],lt:0};
const add=(m)=>{if(B.errors.length<20)B.errors.push(String(m).slice(0,200));};
addEventListener('error',(e)=>{if(!(e instanceof ErrorEvent))return;add((e.message||'erreur')+(e.filename?' @'+e.filename.split('?')[0].slice(-80)+':'+e.lineno:''));},true);
addEventListener('unhandledrejection',(e)=>add('promesse rejetée : '+(e.reason&&e.reason.message||e.reason)));
try{new PerformanceObserver((l)=>{for(const x of l.getEntries())B.lt+=x.duration;}).observe({type:'longtask',buffered:true});}catch(e){}
try{window.alert=()=>{};window.confirm=()=>true;window.prompt=()=>null;}catch(e){}})();"#;

/// Relevé de la page, une fois chargée et stabilisée.
const PROBE_JS: &str = r#"(()=>{const d=document,b=d.body,B=window.__rngBanc||{errors:[],lt:-1};
const txt=b?(b.innerText||'').trim():'';
const vis=(e)=>{const r=e.getBoundingClientRect();if(r.width<30||r.height<20||r.bottom<0||r.top>innerHeight*3)return false;const s=getComputedStyle(e);return s.visibility!=='hidden'&&s.display!=='none'&&+s.opacity>0.05;};
const AD='[id^="google_ads"],[id^="div-gpt-ad"],ins.adsbygoogle,[data-ad-slot],[data-google-query-id],[id*="taboola"],[class*="taboola"],[id*="outbrain"],[class*="outbrain"],[class*="ad-slot"],[class*="adslot"]';
const ADH=/doubleclick|googlesyndication|adnxs|amazon-adsystem|criteo|taboola|outbrain|smartadserver|teads|adform|pubmatic|rubiconproject|adsrvr|moatads|sascdn|seedtag/;
let ads=0;for(const e of d.querySelectorAll(AD))if(vis(e))ads++;for(const f of d.querySelectorAll('iframe'))if(ADH.test(f.src||'')&&vis(f))ads++;
const WALL=/(d[ée]sactive[rz]?|coupe[rz]?) (votre |ton )?(bloqueur|adblock|anti-?pub)|bloqueur de pub\S* (est )?(d[ée]tect|activ)|ad ?block(er)? (is )?(detected|enabled)|disable (your )?ad ?block|ad ?blockers? (are not allowed|violate)|turn off (your )?ad ?block|(whitelist|allowlist) (our|this) (site|website)|liste blanche/i;
let wall='';for(const e of d.querySelectorAll('div,section,dialog,aside,p,h1,h2,h3,ytd-enforcement-message-view-model')){if(e.children.length>60)continue;const t=e.innerText||'';if(t.length<600&&WALL.test(t)&&vis(e)){wall=t.trim().slice(0,160);break;}}
if(!wall&&d.querySelector('ytd-enforcement-message-view-model'))wall='YouTube : mur anti-bloqueur';
const TCAP=/^(just a moment|un instant|attention required|access denied|acc[èe]s refus[ée]|pardon our interruption|403 forbidden|429 too many requests|too many requests|are you a robot|captcha)/i;
const CAP=/captcha|are you (a )?(human|robot)|[êe]tes-vous un (humain|robot)|v[ée]rifi(ez|cation)[^.]{0,30}(humain|robot)|unusual traffic|trafic inhabituel|just a moment|checking your browser|v[ée]rification de (votre )?navigateur|access denied|acc[èe]s refus[ée]|confirm you.re not a bot|attention required|pardon our interruption|too many requests|\b(403|429)\b/i;
const big=(sel)=>[...d.querySelectorAll(sel)].some((e)=>{const r=e.getBoundingClientRect();return r.width>250&&r.height>60&&vis(e);});
const ytbot=[...d.querySelectorAll('.ytp-error,#error-screen,yt-playability-error-supported-renderers')].some((e)=>vis(e)&&/not a bot|pas un robot|robot/i.test(e.innerText||''));
const captcha=TCAP.test((d.title||'').trim())||(txt.length<1500&&CAP.test((d.title||'')+' '+txt))||ytbot||!!d.querySelector('#challenge-form,#cf-challenge-running,iframe[src*="captcha-delivery.com"]')||big('iframe[src*="hcaptcha"],iframe[src*="challenges.cloudflare"],iframe[src*="recaptcha/api2/bframe"]');
const vids=[...d.querySelectorAll('video')];
const pdf=d.contentType==='application/pdf'||!!d.querySelector('embed[type*="pdf"]');
return JSON.stringify({url:location.href,pdf,title:(d.title||'').slice(0,120),ready:d.readyState,text:txt.length,nodes:d.getElementsByTagName('*').length,imgs:d.images.length,canvas:d.querySelectorAll('canvas').length,video:vids.length,playing:vids.some(v=>!v.paused&&v.currentTime>0),iframes:d.querySelectorAll('iframe').length,ads,wall,captcha,errors:B.errors,longtask:Math.round(B.lt)});})()"#;

/// Un site du banc.
#[derive(Clone, Debug)]
pub struct Site {
    pub name: String,
    pub url: String,
    pub cat: String,
}

/// Étape en cours pour le site ouvert.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// attente des listes de filtres (profil neuf)
    Lists,
    /// la page charge
    Loading,
    /// la page est chargée : on laisse venir pubs et murs
    Settling,
    /// relevé demandé, réponse attendue
    Probing,
    /// capture demandée
    Shooting,
}

/// Une étape des essais de fonctions (retour, avance, fenêtres, zoom, navigation privée).
#[derive(Clone, Debug)]
enum FStep {
    Open(&'static str, bool),
    Exec(&'static str, &'static str),
    Back,
    Forward,
    Zoom(f64),
    ClosePrivate,
}

/// Pages publiques et stables pour les essais de fonctions.
const F_HOME: &str = "https://example.com/";

/// Script des essais : (attente avant l'étape en ms, étape).
fn fsteps() -> Vec<(u64, FStep)> {
    use FStep::*;
    vec![
        (0, Open(F_HOME, false)),
        (6000, Exec("home", "document.cookie='rngbanc=1; path=/; max-age=600';location.href")),
        (500, Exec("go", "location.href='https://www.iana.org/help/example-domains';'ok'")),
        (6000, Exec("nav", "location.href")),
        (300, Back),
        (4000, Exec("back", "location.href")),
        (300, Forward),
        (4000, Exec("fwd", "location.href")),
        (300, Back),
        (4000, Exec("popup", "(()=>{let a=null,b=null;try{a=window.open('https://example.org/','_blank');}catch(e){}try{b=window.open('https://example.org/','rngbanc','width=480,height=520');}catch(e){}setTimeout(()=>{try{b&&b.close();}catch(e){}},1500);return JSON.stringify({sansTaille:a!==null,avecTaille:b!==null});})()")),
        (3000, Exec("dpr1", "String(devicePixelRatio)")),
        (300, Zoom(1.5)),
        (1500, Exec("dpr2", "String(devicePixelRatio)")),
        (300, Zoom(1.0)),
        (500, Open(F_HOME, true)),
        (6000, Exec("priv", "document.cookie+'|'+location.href")),
        (300, ClosePrivate),
    ]
}

pub struct Banc {
    pub sites: Vec<Site>,
    pub out: PathBuf,
    /// 0 : bloqueur activé ; 1 : bloqueur coupé
    pass: usize,
    idx: usize,
    step: Step,
    t0: Instant,
    started: Instant,
    loaded: Option<Duration>,
    tab: Option<u32>,
    cur: Value,
    /// relevés : [passage][site]
    results: [Vec<Value>; 2],
    lists_ready: Option<Duration>,
    pub app_start: Instant,
    ready_ms: Option<u128>,
    /// essais de fonctions : étapes restantes, prochaine échéance, réponses
    fsteps: Option<Vec<(u64, FStep)>>,
    fnext: Instant,
    fres: std::collections::HashMap<String, String>,
    ftab: Option<u32>,
}

/// Lit une liste de sites : `{"sites":[{"nom","url","cat"}…]}` ou directement un tableau.
pub fn read_sites(path: &Path) -> Result<Vec<Site>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{} : {e}", path.display()))?;
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{} : {e}", path.display()))?;
    let list = v.get("sites").cloned().unwrap_or(v);
    let arr = list.as_array().ok_or_else(|| format!("{} : liste de sites attendue", path.display()))?;
    let mut out = Vec::new();
    for s in arr {
        let url = s["url"].as_str().unwrap_or("").trim().to_string();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            continue;
        }
        let name = s["nom"].as_str().or(s["name"].as_str()).map(String::from).unwrap_or_else(|| url.clone());
        let cat = s["cat"].as_str().unwrap_or("").to_string();
        out.push(Site { name, url, cat });
    }
    Ok(out)
}

/// Arguments `--banc fichier` (répétable) et `--sortie dossier`. None : pas de banc.
pub fn from_args(args: &[String]) -> Option<Result<(Vec<Site>, PathBuf), String>> {
    let mut files = Vec::new();
    let mut out = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--banc" => files.extend(it.next().cloned()),
            "--sortie" => out = it.next().map(PathBuf::from),
            _ => {}
        }
    }
    if files.is_empty() {
        return None;
    }
    let mut sites = Vec::new();
    for f in &files {
        match read_sites(Path::new(f)) {
            Ok(s) => sites.extend(s),
            Err(e) => return Some(Err(e)),
        }
    }
    if sites.is_empty() {
        return Some(Err("aucun site valable dans la liste".into()));
    }
    let out = out.unwrap_or_else(|| std::env::current_dir().unwrap_or_default().join("banc-rapport"));
    Some(Ok((sites, out)))
}

impl Banc {
    pub fn new(sites: Vec<Site>, out: PathBuf, app_start: Instant) -> Self {
        let _ = std::fs::create_dir_all(out.join("captures"));
        Banc {
            sites,
            out,
            pass: 0,
            idx: 0,
            step: Step::Lists,
            t0: Instant::now(),
            started: Instant::now(),
            loaded: None,
            tab: None,
            cur: Value::Null,
            results: [Vec::new(), Vec::new()],
            lists_ready: None,
            app_start,
            ready_ms: None,
            fsteps: None,
            fnext: Instant::now(),
            fres: Default::default(),
            ftab: None,
        }
    }

    /// Profil neuf dans le dossier de sortie (l'ancien est effacé : il ne contient que des essais).
    pub fn profile(out: &Path) -> PathBuf {
        let p = out.join("profil");
        let _ = std::fs::remove_dir_all(&p);
        p
    }
}

impl App {
    /// Premier tic : la fenêtre est prête.
    pub(super) fn banc_start(&mut self) {
        if let Some(b) = self.banc.as_mut() {
            b.ready_ms = Some(b.app_start.elapsed().as_millis());
            b.t0 = Instant::now();
            println!("banc : {} sites, deux passages (bloqueur activé puis coupé)", b.sites.len());
        }
        self.timers.push((Instant::now() + TICK, Timer::Banc));
    }

    pub(super) fn banc_tick(&mut self) {
        if self.banc.as_ref().map(|b| b.fsteps.is_some()).unwrap_or(false) {
            self.banc_ftick();
            if self.banc.is_some() {
                self.timers.push((Instant::now() + TICK, Timer::Banc));
            }
            return;
        }
        let Some(step) = self.banc.as_ref().map(|b| b.step) else { return };
        match step {
            Step::Lists => {
                let waited = self.banc.as_ref().map(|b| b.t0.elapsed()).unwrap_or_default();
                if self.shared.engine_full.get() || waited > LISTS_TIMEOUT {
                    let full = self.shared.engine_full.get();
                    if let Some(b) = self.banc.as_mut() {
                        b.lists_ready = full.then_some(waited);
                    }
                    self.banc_open();
                }
            }
            Step::Loading => self.banc_poll_load(),
            Step::Settling => {
                let due = self.banc.as_ref().map(|b| b.loaded.map(|l| b.started.elapsed() >= l + SETTLE).unwrap_or(true)).unwrap_or(false);
                if due {
                    self.banc_probe();
                }
            }
            // une réponse est attendue ; un moteur qui ne répond plus ne bloque pas le banc
            Step::Probing | Step::Shooting => {
                let stuck = self.banc.as_ref().map(|b| b.started.elapsed() > LOAD_TIMEOUT + SETTLE + Duration::from_secs(20)).unwrap_or(false);
                if stuck {
                    if let Some(b) = self.banc.as_mut() {
                        b.cur["probe_error"] = json!("la page ne répond plus");
                    }
                    self.banc_next();
                }
            }
        }
        if self.banc.is_some() {
            self.timers.push((Instant::now() + TICK, Timer::Banc));
        }
    }

    /// Ouvre le site courant dans un onglet neuf (l'ancien est fermé : rien ne passe d'un site à l'autre).
    fn banc_open(&mut self) {
        let Some((site, pass)) = self.banc.as_ref().map(|b| (b.sites[b.idx].clone(), b.pass)) else { return };
        // nom de site introuvable depuis cette machine : « injoignable », pas « cassé »
        let host = super::host_of(&site.url);
        let dns = { use std::net::ToSocketAddrs; (host.as_str(), 443).to_socket_addrs().map(|mut a| a.next().is_some()).unwrap_or(false) };
        let old: Vec<u32> = self.tabs.iter().map(|t| t.id).collect();
        self.open_tab(&site.url, false, true, false);
        for id in old {
            if let Some(i) = self.idx_of(id) {
                self.close_tab(i);
            }
        }
        let id = self.tabs.get(self.active).map(|t| t.id);
        if let Some(wv) = self.tabs.get(self.active).and_then(|t| t.wv.as_ref()) {
            let core = wv.webview();
            wv2::set_muted(&core, true);
            wv2::cdp(&core, "Performance.enable", "{}", |_| {});
        }
        let n = self.banc.as_ref().map(|b| b.sites.len()).unwrap_or(0);
        if let Some(b) = self.banc.as_mut() {
            b.tab = id;
            b.step = Step::Loading;
            b.started = Instant::now();
            b.loaded = None;
            b.cur = json!({"nom": site.name, "url": site.url, "cat": site.cat, "bloqueur": pass == 0, "dns": dns});
            println!("banc : [{}] {}/{} {}", if pass == 0 { "avec bloqueur" } else { "sans bloqueur" }, b.idx + 1, n, site.url);
        }
    }

    /// La page a-t-elle fini de charger ?
    fn banc_poll_load(&mut self) {
        let Some(b) = self.banc.as_ref() else { return };
        if b.started.elapsed() > LOAD_TIMEOUT {
            if let Some(b) = self.banc.as_mut() {
                b.cur["timeout"] = json!(true);
            }
            self.banc_probe();
            return;
        }
        let Some(wv) = b.tab.and_then(|id| self.idx_of(id)).and_then(|i| self.tabs[i].wv.as_ref()) else { return };
        let p = self.proxy.clone();
        wv2::exec(&wv.webview(), "JSON.stringify([location.href,document.readyState])", move |r| {
            let _ = p.send_event(Ev::BancLoad(r.unwrap_or_default()));
        });
    }

    /// Réponse au sondage de chargement.
    pub(super) fn banc_on_load(&mut self, res: String) {
        let Some(b) = self.banc.as_mut() else { return };
        if b.step != Step::Loading {
            return;
        }
        // exec rend une chaîne JSON qui contient elle-même du JSON
        let inner: String = serde_json::from_str(&res).unwrap_or(res);
        let v: Value = serde_json::from_str(&inner).unwrap_or(Value::Null);
        let href = v[0].as_str().unwrap_or("");
        if (href.starts_with("http") || href.starts_with("chrome-error")) && v[1] == "complete" {
            b.loaded = Some(b.started.elapsed());
            b.cur["chargement_ms"] = json!(b.started.elapsed().as_millis());
            b.step = Step::Settling;
        }
    }

    fn banc_probe(&mut self) {
        let Some(id) = self.banc.as_ref().and_then(|b| b.tab) else { return };
        if let Some(b) = self.banc.as_mut() {
            b.step = Step::Probing;
        }
        let Some(i) = self.idx_of(id) else {
            self.banc_next();
            return;
        };
        let t = &self.tabs[i];
        if let Some(b) = self.banc.as_mut() {
            b.cur["requetes"] = json!(t.ts.seen.get());
            b.cur["bloquees"] = json!(t.ts.blocked.get());
            b.cur["scriptlets_ko"] = json!(t.ts.scriptlet_bytes.get() / 1024);
        }
        let Some(wv) = t.wv.as_ref() else {
            self.banc_next();
            return;
        };
        let core = wv.webview();
        let p = self.proxy.clone();
        // temps passé dans les scripts et mémoire (Windows : outils de développement du moteur)
        let p2 = self.proxy.clone();
        wv2::cdp(&core, "Performance.getMetrics", "{}", move |r| {
            let _ = p2.send_event(Ev::BancPerf(r));
        });
        wv2::exec(&core, PROBE_JS, move |r| {
            let _ = p.send_event(Ev::BancProbe(r));
        });
    }

    /// Mesures du moteur : durée des scripts, des tâches, mémoire JavaScript.
    pub(super) fn banc_on_perf(&mut self, res: Option<String>) {
        let Some(b) = self.banc.as_mut() else { return };
        let Some(v) = res.and_then(|r| serde_json::from_str::<Value>(&r).ok()) else { return };
        let get = |name: &str| v["metrics"].as_array().and_then(|m| m.iter().find(|x| x["name"] == name)).and_then(|x| x["value"].as_f64());
        if let Some(s) = get("ScriptDuration") {
            b.cur["scripts_ms"] = json!((s * 1000.0).round());
        }
        if let Some(s) = get("TaskDuration") {
            b.cur["taches_ms"] = json!((s * 1000.0).round());
        }
        if let Some(m) = get("JSHeapUsedSize") {
            b.cur["memoire_js_mo"] = json!((m / 1_048_576.0 * 10.0).round() / 10.0);
        }
    }

    pub(super) fn banc_on_probe(&mut self, res: Option<String>) {
        let Some(b) = self.banc.as_mut() else { return };
        if b.step != Step::Probing {
            return;
        }
        let inner: Option<String> = res.as_ref().and_then(|r| serde_json::from_str::<String>(r).ok());
        match inner.and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
            Some(v) => {
                if let (Some(cur), Some(obj)) = (b.cur.as_object_mut(), v.as_object()) {
                    for (k, x) in obj {
                        cur.insert(k.clone(), x.clone());
                    }
                }
            }
            None => b.cur["probe_error"] = json!("la page n'a pas répondu au relevé"),
        }
        b.step = Step::Shooting;
        let id = b.tab;
        // capture d'écran (Windows) ; ailleurs, on passe
        let Some(wv) = id.and_then(|id| self.idx_of(id)).and_then(|i| self.tabs[i].wv.as_ref()) else {
            self.banc_next();
            return;
        };
        let p = self.proxy.clone();
        wv2::cdp(&wv.webview(), "Page.captureScreenshot", r#"{"format":"jpeg","quality":70,"fromSurface":true}"#, move |r| {
            let _ = p.send_event(Ev::BancShot(r));
        });
    }

    pub(super) fn banc_on_shot(&mut self, res: Option<String>) {
        let Some(b) = self.banc.as_mut() else { return };
        if b.step != Step::Shooting {
            return;
        }
        let data = res.and_then(|r| serde_json::from_str::<Value>(&r).ok()).and_then(|v| v["data"].as_str().map(String::from));
        if let Some(d) = data {
            if let Some(bytes) = rustngo::util::b64_decode(&d) {
                let name = format!("{:02}-{}.jpg", b.idx + 1, if b.pass == 0 { "avec" } else { "sans" });
                if std::fs::write(b.out.join("captures").join(&name), bytes).is_ok() {
                    b.cur["capture"] = json!(format!("captures/{name}"));
                }
            }
        }
        self.banc_next();
    }

    /// Site suivant, passage suivant, ou fin.
    fn banc_next(&mut self) {
        let Some(b) = self.banc.as_mut() else { return };
        // une page qui n'a pas chargé ou reste blanche est réessayée une fois : certains sites
        // ne répondent pas toujours (vu sur Microsoft 365), le banc ne doit pas accuser le bloqueur à tort
        if (failed(&b.cur) || blank(&b.cur)) && b.cur["dns"] != false && b.cur["captcha"] != true && b.cur.get("essai_1").is_none() {
            let first = std::mem::take(&mut b.cur);
            self.banc_open();
            if let Some(b) = self.banc.as_mut() {
                b.cur["essai_1"] = first;
            }
            return;
        }
        let done = std::mem::take(&mut b.cur);
        b.results[b.pass].push(done);
        b.idx += 1;
        if b.idx < b.sites.len() {
            self.banc_open();
            return;
        }
        if b.pass == 0 {
            b.pass = 1;
            b.idx = 0;
            println!("banc : second passage, bloqueur coupé");
            self.set_setting("adblock_enabled", json!(false));
            self.banc_open();
            return;
        }
        if b.fsteps.is_none() && b.fres.is_empty() {
            // les sites sont faits : essais de fonctions, bloqueur remis
            println!("banc : essais de fonctions");
            b.fsteps = Some(fsteps());
            b.fnext = Instant::now();
            self.set_setting("adblock_enabled", json!(true));
            return;
        }
        self.banc_finish();
    }

    fn banc_finish(&mut self) {
        let Some(out) = self.banc.as_ref().map(|b| b.out.clone()) else { return };
        match self.banc_report() {
            Ok(summary) => {
                println!("banc terminé : {summary}");
                debug_log(&self.paths, &format!("banc terminé : {summary} ({})", out.display()));
            }
            Err(e) => eprintln!("banc : rapport impossible : {e}"),
        }
        self.banc = None;
        std::process::exit(0);
    }

    /// Étape suivante des essais de fonctions, quand son heure est venue.
    fn banc_ftick(&mut self) {
        let Some(b) = self.banc.as_mut() else { return };
        if Instant::now() < b.fnext {
            return;
        }
        let Some(steps) = b.fsteps.as_mut() else { return };
        if steps.is_empty() {
            b.fsteps = None;
            b.fres.insert("_fin".into(), String::new());
            self.banc_finish();
            return;
        }
        let (_, step) = steps.remove(0);
        let wait = steps.first().map(|(w, _)| *w).unwrap_or(500);
        b.fnext = Instant::now() + Duration::from_millis(wait);
        let ftab = b.ftab;
        match step {
            FStep::Open(url, private) => {
                let old: Vec<u32> = if private { Vec::new() } else { self.tabs.iter().map(|t| t.id).collect() };
                self.open_tab(url, private, true, false);
                for id in old {
                    if let Some(i) = self.idx_of(id) {
                        self.close_tab(i);
                    }
                }
                let id = self.tabs.get(self.active).map(|t| t.id);
                if let Some(b) = self.banc.as_mut() {
                    if !private {
                        b.ftab = id;
                    }
                }
            }
            FStep::Exec(label, js) => {
                if let Some(wv) = self.tabs.get(self.active).and_then(|t| t.wv.as_ref()) {
                    let p = self.proxy.clone();
                    wv2::exec(&wv.webview(), js, move |r| {
                        let _ = p.send_event(Ev::BancFn(label.to_string(), r));
                    });
                }
            }
            FStep::Back => {
                if let Some(wv) = self.tabs.get(self.active).and_then(|t| t.wv.as_ref()) {
                    let _ = wv.go_back();
                }
            }
            FStep::Forward => {
                if let Some(wv) = self.tabs.get(self.active).and_then(|t| t.wv.as_ref()) {
                    let _ = wv.go_forward();
                }
            }
            FStep::Zoom(z) => {
                if let Some(wv) = self.tabs.get(self.active).and_then(|t| t.wv.as_ref()) {
                    let _ = wv.zoom(z);
                }
            }
            FStep::ClosePrivate => {
                if let Some(i) = self.tabs.iter().position(|t| t.private) {
                    self.close_tab(i);
                }
                if let Some(i) = ftab.and_then(|id| self.idx_of(id)) {
                    self.show_tab(i);
                }
            }
        }
    }

    /// Réponse d'une étape des essais de fonctions.
    pub(super) fn banc_on_fn(&mut self, label: String, res: Option<String>) {
        let Some(b) = self.banc.as_mut() else { return };
        let v = res.map(|r| serde_json::from_str::<String>(&r).unwrap_or(r)).unwrap_or_default();
        b.fres.insert(label, v);
    }

    /// Écrit rapport.json et rapport.html.
    fn banc_report(&self) -> std::io::Result<String> {
        let b = self.banc.as_ref().expect("banc");
        let mut rows = Vec::new();
        let mut count = std::collections::BTreeMap::<&str, usize>::new();
        for (i, site) in b.sites.iter().enumerate() {
            let on = b.results[0].get(i).cloned().unwrap_or(Value::Null);
            let off = b.results[1].get(i).cloned().unwrap_or(Value::Null);
            let (verdict, causes) = verdict(&on, &off);
            *count.entry(verdict).or_default() += 1;
            rows.push(json!({"nom": site.name, "url": site.url, "cat": site.cat, "verdict": verdict, "causes": causes, "avec_bloqueur": on, "sans_bloqueur": off}));
        }
        let summary = format!(
            "{} OK, {} gêné(s), {} cassé(s), {} non concluant(s)",
            count.get("ok").unwrap_or(&0),
            count.get("gene").unwrap_or(&0),
            count.get("casse").unwrap_or(&0),
            count.get("non_concluant").unwrap_or(&0)
        );
        let fonctions = functions(&b.fres);
        let report = json!({
            "fonctions": fonctions,
            "version": env!("CARGO_PKG_VERSION"),
            "systeme": if cfg!(windows) { "Windows (WebView2)" } else { "Linux (WebKitGTK)" },
            "date_ms": rustngo::util::now_ms(),
            "demarrage_ms": b.ready_ms,
            "listes_pretes_ms": b.lists_ready.map(|d| d.as_millis()),
            "resume": summary,
            "sites": rows,
        });
        std::fs::write(b.out.join("rapport.json"), serde_json::to_vec_pretty(&report)?)?;
        std::fs::write(b.out.join("rapport.html"), html(&report))?;
        Ok(summary)
    }
}

fn num(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or(0.0)
}

/// Page qui n'a pas chargé (nom introuvable, délai dépassé, page d'erreur du moteur, relevé impossible).
fn failed(v: &Value) -> bool {
    v.is_null() || v["dns"] == false || v["timeout"] == true && v["ready"] != "complete" || v["url"].as_str().map(|u| u.starts_with("chrome-error") || u.starts_with("about:")).unwrap_or(true) || v.get("probe_error").is_some()
}

/// Page blanche : presque pas de texte et rien à voir (un PDF affiché n'est pas une page blanche).
fn blank(v: &Value) -> bool {
    v["pdf"] != true && !failed(v) && (num(v, "text") < 40.0 && num(v, "imgs") + num(v, "video") + num(v, "canvas") + num(v, "iframes") == 0.0 || num(v, "nodes") < 12.0)
}

/// Verdict d'un site d'après ses deux passages : ok, gêné, cassé ou non concluant, avec les causes.
/// Les simples remarques (quelques erreurs JavaScript, une vidéo de fil d'actualité) commencent par « remarque » et ne changent pas le verdict.
pub fn verdict(on: &Value, off: &Value) -> (&'static str, Vec<String>) {
    let (v, causes) = verdict_raw(on, off);
    if v == "gene" && causes.iter().all(|c| c.starts_with("remarque")) {
        return ("ok", causes);
    }
    (v, causes)
}

fn verdict_raw(on: &Value, off: &Value) -> (&'static str, Vec<String>) {
    if on["captcha"] == true || off["captcha"] == true {
        return ("non_concluant", vec!["captcha ou contrôle anti-robot (adresse de la machine de test)".into()]);
    }
    if failed(on) && failed(off) {
        return ("non_concluant", vec!["site injoignable depuis cette machine (réseau, pays ou blocage), avec et sans bloqueur".into()]);
    }
    if (failed(on) || blank(on)) && !(failed(off) || blank(off)) {
        let what = if failed(on) { "ne charge pas" } else { "page blanche" };
        return ("casse", vec![format!("cassé par le bloqueur : {what} avec, normal sans")]);
    }
    if blank(on) && blank(off) || failed(off) && blank(on) {
        return ("casse", vec!["page blanche même sans bloqueur : le moteur ou le site, pas le bloqueur".into()]);
    }
    let mut causes = Vec::new();
    let mut broken = false;
    if failed(off) && !failed(on) {
        causes.push("remarque : sans bloqueur, la page n'a pas répondu (site instable)".to_string());
    }
    if num(off, "video") > 0.0 && num(on, "video") == 0.0 {
        // sur un site vidéo, c'est le lecteur ; ailleurs, souvent une vidéo de fil qui change d'un chargement à l'autre
        let cat = on["cat"].as_str().unwrap_or("");
        if cat.contains("vidéo") || cat.contains("streaming") {
            causes.push("lecteur vidéo absent avec le bloqueur".to_string());
            broken = true;
        } else {
            causes.push("remarque : une vidéo de la page manque avec le bloqueur".to_string());
        }
    }
    let wall_on = on["wall"].as_str().map(|s| !s.is_empty()).unwrap_or(false);
    let wall_off = off["wall"].as_str().map(|s| !s.is_empty()).unwrap_or(false);
    if wall_on && !wall_off {
        causes.push(format!("mur anti-bloqueur : « {} »", on["wall"].as_str().unwrap_or("")));
    } else if wall_on && wall_off {
        causes.push(format!("message anti-bloqueur même sans bloqueur (le site détecte autre chose) : « {} »", on["wall"].as_str().unwrap_or("")));
    }
    if num(on, "ads") > 0.0 {
        causes.push(format!("{} pub(s) encore visible(s)", num(on, "ads")));
    }
    let errs = |v: &Value| v["errors"].as_array().map(|a| a.len()).unwrap_or(0) as f64;
    // des scripts de pub bloqués font souvent quelques erreurs sans gêne visible
    let more = errs(on) - errs(off);
    if more >= 10.0 {
        causes.push(format!("{more} erreurs JavaScript en plus avec le bloqueur"));
    } else if more >= 3.0 {
        causes.push(format!("remarque : {more} erreur(s) JavaScript en plus avec le bloqueur"));
    }
    // scripts : mesure du moteur (Windows), sinon tâches longues
    let slow = (num(on, "scripts_ms") - num(off, "scripts_ms")).max(num(on, "longtask") - num(off, "longtask"));
    if slow > 2000.0 {
        causes.push(format!("scripts plus lents de {:.1} s avec le bloqueur", slow / 1000.0));
    }
    if num(on, "chargement_ms") > 8000.0 && num(on, "chargement_ms") > 2.0 * num(off, "chargement_ms").max(1.0) {
        causes.push(format!("chargement lent avec le bloqueur ({:.1} s contre {:.1} s)", num(on, "chargement_ms") / 1000.0, num(off, "chargement_ms") / 1000.0));
    }
    if broken {
        ("casse", causes)
    } else if causes.is_empty() {
        ("ok", causes)
    } else {
        ("gene", causes)
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Résultats des essais de fonctions : ok, échec, connu (bug déjà noté pour un lot) ou non concluant.
pub fn functions(r: &std::collections::HashMap<String, String>) -> Vec<Value> {
    let get = |k: &str| r.get(k).map(String::as_str).unwrap_or("");
    let mut out = Vec::new();
    let mut add = |nom: &str, res: &str, detail: String| out.push(json!({"nom": nom, "resultat": res, "detail": detail}));
    let home_ok = get("home").contains("example.com");
    let nav_ok = get("nav").contains("iana.org");
    if !home_ok || !nav_ok {
        add("Retour et avance", "non_concluant", format!("pages d'essai injoignables ({} / {})", get("home"), get("nav")));
    } else {
        let back = get("back").contains("example.com");
        let fwd = get("fwd").contains("iana.org");
        add("Retour", if back { "ok" } else { "echec" }, format!("après « retour » : {}", get("back")));
        add("Avance", if fwd { "ok" } else { "echec" }, format!("après « avance » : {}", get("fwd")));
    }
    match serde_json::from_str::<Value>(get("popup")) {
        Ok(p) => {
            let with = p["avecTaille"] == true;
            let without = p["sansTaille"] == true;
            add("Fenêtre de connexion (window.open avec taille)", if with { "ok" } else { "echec" }, if with { "le site garde le lien avec la fenêtre".into() } else { "le site reçoit « null »".into() });
            add(
                "Nouvelle page (window.open sans taille)",
                if without { "ok" } else { "connu" },
                if without { "le site garde le lien avec la page".into() } else { "le site reçoit « null » : page rouverte en onglet (constat du lot 3)".into() },
            );
        }
        Err(_) => add("Fenêtres ouvertes par un site", "non_concluant", format!("pas de réponse ({})", get("popup"))),
    }
    let d1: f64 = get("dpr1").parse().unwrap_or(0.0);
    let d2: f64 = get("dpr2").parse().unwrap_or(0.0);
    if d1 > 0.0 && d2 > 0.0 {
        let ratio = d2 / d1;
        let ok = (1.4..1.6).contains(&ratio);
        add("Zoom", if ok { "ok" } else { "non_concluant" }, format!("rapport mesuré {ratio:.2} (attendu 1,50){}", if ok { "" } else { " : ce moteur ne le reflète peut-être pas dans devicePixelRatio" }));
    } else {
        add("Zoom", "non_concluant", "mesure impossible".into());
    }
    let priv_ = get("priv");
    if !home_ok || !priv_.contains("example.com") {
        add("Navigation privée isolée", "non_concluant", format!("page d'essai injoignable ({priv_})"));
    } else {
        let leak = priv_.contains("rngbanc");
        add("Navigation privée isolée", if leak { "echec" } else { "ok" }, if leak { "l'onglet privé voit un cookie de l'onglet normal".into() } else { "aucun cookie de l'onglet normal".into() });
    }
    out
}

/// Rapport lisible : un tableau, une ligne par site, captures avec et sans bloqueur.
fn html(r: &Value) -> String {
    let label = |v: &str| match v {
        "ok" => ("OK", "ok"),
        "gene" => ("Gêné", "gene"),
        "casse" => ("Cassé", "casse"),
        _ => ("Non concluant", "nc"),
    };
    let cell = |v: &Value| {
        if v.is_null() {
            return "<td>—</td>".to_string();
        }
        let s = |k: &str| v[k].as_f64().map(|x| format!("{x}")).unwrap_or_else(|| "—".into());
        let load = v["chargement_ms"].as_f64().map(|x| format!("{:.1} s", x / 1000.0)).unwrap_or_else(|| if v["timeout"] == true { "délai dépassé".into() } else { "—".into() });
        let shot = v["capture"].as_str().map(|c| format!("<a href=\"{0}\"><img src=\"{0}\" alt=\"\"></a>", esc(c))).unwrap_or_default();
        let errs = v["errors"].as_array().map(|a| a.iter().filter_map(|e| e.as_str()).map(esc).collect::<Vec<_>>().join("<br>")).unwrap_or_default();
        format!(
            "<td>{shot}<div class=m>{load} · {} req. · {} bloquées · pubs {} · scripts {} ms</div>{}{}</td>",
            s("requetes"),
            s("bloquees"),
            s("ads"),
            v["scripts_ms"].as_f64().or(v["longtask"].as_f64()).map(|x| x.to_string()).unwrap_or_else(|| "—".into()),
            v["wall"].as_str().filter(|w| !w.is_empty()).map(|w| format!("<div class=w>Mur : {}</div>", esc(w))).unwrap_or_default(),
            if errs.is_empty() { String::new() } else { format!("<details><summary>Erreurs JS</summary><div class=e>{errs}</div></details>") }
        )
    };
    let mut fns = String::new();
    for f in r["fonctions"].as_array().into_iter().flatten() {
        let (l, c) = match f["resultat"].as_str().unwrap_or("") {
            "ok" => ("OK", "ok"),
            "echec" => ("Échec", "casse"),
            "connu" => ("Connu", "gene"),
            _ => ("Non concluant", "nc"),
        };
        fns += &format!("<tr><td>{}</td><td><span class=\"v {c}\">{l}</span></td><td>{}</td></tr>\n", esc(f["nom"].as_str().unwrap_or("")), esc(f["detail"].as_str().unwrap_or("")));
    }
    let mut rows = String::new();
    for s in r["sites"].as_array().into_iter().flatten() {
        let (l, c) = label(s["verdict"].as_str().unwrap_or(""));
        let causes = s["causes"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(esc).collect::<Vec<_>>().join("<br>")).unwrap_or_default();
        rows += &format!(
            "<tr><td><b>{0}</b><br><a href=\"{1}\">{1}</a><br><span class=c>{2}</span></td><td><span class=\"v {c}\">{l}</span><div class=cause>{causes}</div></td>{3}{4}</tr>\n",
            esc(s["nom"].as_str().unwrap_or("")),
            esc(s["url"].as_str().unwrap_or("")),
            esc(s["cat"].as_str().unwrap_or("")),
            cell(&s["avec_bloqueur"]),
            cell(&s["sans_bloqueur"])
        );
    }
    format!(
        r#"<!doctype html><html lang="fr"><meta charset="utf-8"><title>Banc d'essai RustNgo {v}</title>
<style>body{{font:14px/1.45 system-ui,sans-serif;margin:24px;color:#1d1d1f}}h1{{font-size:22px;margin:0 0 4px}}p{{margin:4px 0 16px;color:#555}}
table{{border-collapse:collapse;width:100%}}td,th{{border-top:1px solid #ddd;padding:8px;vertical-align:top;text-align:left}}th{{font-size:12px;color:#666}}
img{{width:260px;border:1px solid #ccc;border-radius:4px;display:block}}.m{{font-size:12px;color:#555;margin-top:4px}}.c{{font-size:12px;color:#777}}
.v{{display:inline-block;padding:2px 8px;border-radius:10px;font-weight:600;font-size:12px}}.ok{{background:#d7f5dd;color:#11632a}}.gene{{background:#fff0c2;color:#7a5300}}.casse{{background:#ffd9d6;color:#9a1c12}}.nc{{background:#e6e6e6;color:#444}}
.cause{{font-size:12px;margin-top:6px}}.w{{font-size:12px;color:#9a1c12}}.e{{font-size:11px;color:#9a1c12;max-width:260px;word-break:break-word}}a{{color:#1257c9;word-break:break-all}}</style>
<h1>Banc d'essai RustNgo {v}</h1><p>{sys} · {res} · démarrage (code de RustNgo, avant le premier affichage) : {ready} ms · listes de filtres prêtes en {lists}</p>
<table><tr><th>Site</th><th>Verdict</th><th>Avec bloqueur</th><th>Sans bloqueur</th></tr>
{rows}</table>
<h2 style="font-size:18px;margin:28px 0 8px">Fonctions</h2><table><tr><th>Essai</th><th>Résultat</th><th>Détail</th></tr>
{fns}</table></html>"#,
        v = esc(r["version"].as_str().unwrap_or("")),
        sys = esc(r["systeme"].as_str().unwrap_or("")),
        res = esc(r["resume"].as_str().unwrap_or("")),
        ready = r["demarrage_ms"].as_u64().map(|x| x.to_string()).unwrap_or_else(|| "—".into()),
        lists = r["listes_pretes_ms"].as_u64().map(|x| format!("{:.1} s", x as f64 / 1000.0)).unwrap_or_else(|| "— (pas prêtes)".into()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(extra: Value) -> Value {
        let mut v = json!({"url": "https://site.fr/", "ready": "complete", "text": 5000, "nodes": 800, "imgs": 20, "video": 0, "canvas": 0, "iframes": 2, "ads": 0, "wall": "", "captcha": false, "errors": [], "longtask": 100, "chargement_ms": 1500});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        v
    }

    #[test]
    fn verdicts() {
        assert_eq!(verdict(&page(json!({})), &page(json!({}))).0, "ok");
        // captcha : non concluant, jamais « cassé »
        assert_eq!(verdict(&page(json!({"captcha": true, "text": 10, "imgs": 0, "iframes": 0})), &page(json!({}))).0, "non_concluant");
        // injoignable dans les deux cas
        let err = json!({"url": "chrome-error://chromewebdata/", "ready": "complete"});
        assert_eq!(verdict(&err, &err).0, "non_concluant");
        let nodns = page(json!({"dns": false, "text": 0, "nodes": 5, "imgs": 0, "iframes": 0}));
        assert_eq!(verdict(&nodns, &nodns).0, "non_concluant");
        // page blanche seulement avec le bloqueur : cassé par le bloqueur
        let (v, c) = verdict(&page(json!({"text": 0, "imgs": 0, "iframes": 0, "nodes": 8})), &page(json!({})));
        assert_eq!(v, "casse");
        assert!(c[0].contains("par le bloqueur"));
        // blanche des deux côtés : pas le bloqueur
        let b = page(json!({"text": 0, "imgs": 0, "iframes": 0, "nodes": 8}));
        assert!(verdict(&b, &b).1[0].contains("pas le bloqueur"));
        // mur et pubs : gêné
        let (v, c) = verdict(&page(json!({"wall": "Désactivez votre bloqueur de publicités", "ads": 2})), &page(json!({})));
        assert_eq!(v, "gene");
        assert_eq!(c.len(), 2);
        // scripts du bloqueur trop lents (le blocage de YouTube en 0.9.0 aurait été vu)
        assert_eq!(verdict(&page(json!({"scripts_ms": 14000})), &page(json!({"scripts_ms": 900}))).0, "gene");
        // un PDF affiché n'est pas une page blanche
        let pdf = page(json!({"pdf": true, "text": 0, "imgs": 0, "iframes": 0, "nodes": 5}));
        assert_eq!(verdict(&pdf, &pdf).0, "ok");
        // lecteur vidéo disparu avec le bloqueur : cassé sur un site vidéo, simple remarque ailleurs
        assert_eq!(verdict(&page(json!({"video": 0, "cat": "vidéo"})), &page(json!({"video": 1}))).0, "casse");
        assert_eq!(verdict(&page(json!({"video": 0, "cat": "réseaux sociaux"})), &page(json!({"video": 1}))).0, "ok");
        // quelques erreurs JavaScript : remarque ; beaucoup : gêné
        let e = |n: usize| page(json!({"errors": vec!["x"; n]}));
        assert_eq!(verdict(&e(4), &e(0)).0, "ok");
        assert_eq!(verdict(&e(12), &e(0)).0, "gene");
    }

    #[test]
    fn essais_de_fonctions() {
        let m = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<std::collections::HashMap<_, _>>();
        let r = functions(&m(&[
            ("home", "https://example.com/"),
            ("nav", "https://www.iana.org/help/example-domains"),
            ("back", "https://example.com/"),
            ("fwd", "https://www.iana.org/help/example-domains"),
            ("popup", r#"{"sansTaille":false,"avecTaille":true}"#),
            ("dpr1", "1"),
            ("dpr2", "1.5"),
            ("priv", "|https://example.com/"),
        ]));
        let res: Vec<&str> = r.iter().map(|x| x["resultat"].as_str().unwrap()).collect();
        assert_eq!(res, vec!["ok", "ok", "ok", "connu", "ok", "ok"]);
        // fuite de cookie en navigation privée : échec
        let r = functions(&m(&[("home", "https://example.com/"), ("priv", "rngbanc=1|https://example.com/")]));
        assert_eq!(r.last().unwrap()["resultat"], "echec");
        // rien n'a répondu : non concluant, jamais « échec »
        assert!(functions(&m(&[])).iter().all(|x| x["resultat"] == "non_concluant"));
    }

    #[test]
    fn liste_de_sites() {
        let d = std::env::temp_dir().join(format!("rustngo-banc-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let f = d.join("sites.json");
        std::fs::write(&f, r#"{"sites":[{"nom":"Le Monde","url":"https://www.lemonde.fr","cat":"presse"},{"url":"pas une adresse"},{"name":"Wiki","url":"https://fr.wikipedia.org"}]}"#).unwrap();
        let s = read_sites(&f).unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].name, "Wiki");
        let args: Vec<String> = ["RustNgo", "--banc", f.to_str().unwrap(), "--sortie", "x"].iter().map(|s| s.to_string()).collect();
        let (sites, out) = from_args(&args).unwrap().unwrap();
        assert_eq!(sites.len(), 2);
        assert_eq!(out, PathBuf::from("x"));
        assert!(from_args(&["RustNgo".to_string()]).is_none());
    }
}
