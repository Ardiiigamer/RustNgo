//! Panneaux « Nettoyage et optimisation » et « Claude ».

use super::claude::{self, reply_err, reply_ok, ClaudeReq};
use super::{systools, wv2, App, Ev};
use rustngo::cleaner;
use rustngo::util::{host_matches, host_of, human_size, now_ms, to_url};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wry::WebViewExtWindows;

#[derive(Default)]
pub struct SysState {
    pub scan: Option<Value>,
    pub busy: String,
    pub message: String,
}

pub struct Pending {
    pub tool: String,
    pub args: Value,
    pub tab_id: u32,
    pub host: String,
    pub text: String,
    pub reply: Sender<String>,
    pub deadline: Instant,
}

#[derive(Default)]
pub struct ClaudeState {
    pub token: String,
    pub enabled: Arc<AtomicBool>,
    pub server: bool,
    pub pending: VecDeque<Pending>,
    pub allowed_hosts: HashSet<String>,
    pub log: VecDeque<Value>,
    pub labels: HashMap<u32, HashMap<u64, String>>,
    pub last_call: Option<u64>,
    pub config_msg: String,
}

fn env_var(k: &str) -> Option<String> {
    std::env::var(k).ok()
}

/// Tâches lancées en administrateur (`RustNgo.exe --elevated …`), après accord UAC.
pub fn elevated_task(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("clean") => {
            let ids: Vec<&str> = args.get(1).map(|s| s.split(',').collect()).unwrap_or_default();
            for c in cleaner::categories(&env_var).iter().filter(|c| c.admin && ids.contains(&c.id)) {
                cleaner::clean(c);
            }
            0
        }
        Some("startup") => {
            let (Some(src), Some(en), Some(name)) = (args.get(1), args.get(2), args.get(3).and_then(|h| systools::unhex(h))) else {
                return 2;
            };
            if systools::set_startup(src, &name, en == "1") {
                0
            } else {
                1
            }
        }
        _ => 2,
    }
}

impl App {
    fn rustngo_cache_category(&self) -> cleaner::Category {
        let base = self.paths.webview().join("EBWebView").join("Default");
        let t = |p: PathBuf| cleaner::Target { dir: p, prefix: None, min_age: Duration::ZERO };
        cleaner::Category {
            id: "rustngo_cache",
            label: "Cache de RustNgo",
            desc: "Images et fichiers mis en cache par ce navigateur (aucun cookie ni mot de passe).",
            admin: false,
            default_on: true,
            special: true,
            targets: vec![t(base.join("Cache")), t(base.join("Code Cache")), t(base.join("GPUCache"))],
        }
    }

    // ============================================================== Système

    pub(super) fn system_data(&self) -> Value {
        let (total, avail, load) = systools::memory();
        let (free, dtotal) = systools::disk("C:\\");
        let (plans, active) = systools::power_plans();
        let procs: Vec<Value> = systools::top_processes(8).into_iter().map(|(n, b, c)| json!([n, b, c])).collect();
        json!({
            "ram": {"total": total, "avail": avail, "load": load},
            "disk": {"free": free, "total": dtotal},
            "scan": self.sys.scan, "busy": self.sys.busy, "message": self.sys.message,
            "startup": systools::startup_items(),
            "power": {"plans": plans, "active": active},
            "lean": systools::lean_visuals(), "gameMode": systools::game_mode(),
            "procs": procs,
        })
    }

    pub(super) fn on_system_msg(&mut self, t: &str, m: &Value) {
        match t {
            "sysRefresh" => self.panel_dirty = true,
            "sysScan" => {
                if !self.sys.busy.is_empty() {
                    return;
                }
                self.sys.busy = "scan".into();
                self.sys.message = "Analyse en cours…".into();
                self.panel_dirty = true;
                let p = self.proxy.clone();
                let own = self.rustngo_cache_category();
                std::thread::spawn(move || {
                    let mut cats = vec![];
                    let mut all = cleaner::categories(&env_var);
                    all.insert(1, own);
                    for c in &all {
                        let (bytes, files) = if c.id == "recycle" {
                            let (b, n) = systools::recycle_bin();
                            (b, n.max(0) as u64)
                        } else {
                            let s = cleaner::scan(c);
                            (s.bytes, s.files)
                        };
                        cats.push(json!({"id": c.id, "label": c.label, "desc": c.desc, "admin": c.admin, "on": c.default_on, "bytes": bytes, "files": files}));
                    }
                    let _ = p.send_event(Ev::System("scan".into(), json!(cats)));
                });
            }
            "sysClean" => {
                if !self.sys.busy.is_empty() {
                    return;
                }
                let ids: Vec<String> = m["ids"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
                if ids.is_empty() {
                    return;
                }
                self.sys.busy = "clean".into();
                self.sys.message = "Nettoyage en cours…".into();
                self.panel_dirty = true;
                if ids.iter().any(|i| i == "rustngo_cache") {
                    let now = now_ms() as f64 / 1000.0;
                    wv2::clear_data(&self.toolbar.webview(), wv2::DATA_CACHE, 0.0, now + 60.0, |_| {});
                }
                let before: u64 = self.sys.scan.as_ref().and_then(|s| s.as_array()).map(|a| a.iter().filter(|c| ids.iter().any(|i| c["id"] == i.as_str())).map(|c| c["bytes"].as_u64().unwrap_or(0)).sum()).unwrap_or(0);
                let p = self.proxy.clone();
                let own = self.rustngo_cache_category();
                std::thread::spawn(move || {
                    let cats = cleaner::categories(&env_var);
                    let mut errors = vec![];
                    for c in cats.iter().filter(|c| ids.iter().any(|i| i == c.id)) {
                        if c.id == "recycle" {
                            systools::empty_recycle_bin();
                        } else if !c.admin {
                            cleaner::clean(c);
                        }
                    }
                    let admin: Vec<&str> = cats.iter().filter(|c| c.admin && ids.iter().any(|i| i == c.id)).map(|c| c.id).collect();
                    if !admin.is_empty() {
                        if let Err(e) = systools::run_elevated(&systools::self_exe(), &format!("--elevated clean {}", admin.join(","))) {
                            errors.push(e);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(800));
                    let mut after = 0u64;
                    for c in cats.iter().filter(|c| ids.iter().any(|i| i == c.id)) {
                        after += if c.id == "recycle" { systools::recycle_bin().0 } else { cleaner::scan(c).bytes };
                    }
                    if ids.iter().any(|i| i == "rustngo_cache") {
                        after += cleaner::scan(&own).bytes;
                    }
                    let freed = before.saturating_sub(after);
                    let mut msg = format!("Nettoyage terminé : {} libérés.", human_size(freed));
                    if after > 0 {
                        msg.push_str(&format!(" {} n'ont pas pu être supprimés (fichiers en cours d'utilisation ou trop récents).", human_size(after)));
                    }
                    for e in errors {
                        msg.push(' ');
                        msg.push_str(&e);
                    }
                    let _ = p.send_event(Ev::System("cleaned".into(), json!(msg)));
                });
            }
            "sysStartup" => {
                let src = m["source"].as_str().unwrap_or("").to_string();
                let name = m["name"].as_str().unwrap_or("").to_string();
                let enable = m["enable"].as_bool().unwrap_or(true);
                if systools::startup_needs_admin(&src) {
                    self.sys.busy = "startup".into();
                    self.panel_dirty = true;
                    let p = self.proxy.clone();
                    std::thread::spawn(move || {
                        let args = format!("--elevated startup {} {} {}", src, if enable { 1 } else { 0 }, systools::hex(&name));
                        let msg = match systools::run_elevated(&systools::self_exe(), &args) {
                            Ok(0) => String::new(),
                            Ok(_) => "La modification n'a pas pu être enregistrée.".into(),
                            Err(e) => e,
                        };
                        let _ = p.send_event(Ev::System("startup".into(), json!(msg)));
                    });
                } else {
                    self.sys.message = if systools::set_startup(&src, &name, enable) {
                        format!("« {name} » {} au démarrage.", if enable { "réactivé" } else { "désactivé" })
                    } else {
                        "La modification a échoué.".into()
                    };
                    self.panel_dirty = true;
                }
            }
            "sysPower" => {
                let g = m["v"].as_str().unwrap_or("");
                self.sys.message = if systools::set_power_plan(g) { "Mode d'alimentation changé.".into() } else { "Impossible de changer le mode d'alimentation.".into() };
                self.panel_dirty = true;
            }
            "sysLean" => {
                systools::set_lean_visuals(m["on"].as_bool().unwrap_or(false));
                self.panel_dirty = true;
            }
            "sysGame" => {
                systools::set_game_mode(m["on"].as_bool().unwrap_or(true));
                self.panel_dirty = true;
            }
            "sysRestore" => {
                if !self.sys.busy.is_empty() {
                    return;
                }
                self.sys.busy = "restore".into();
                self.sys.message = "Création du point de restauration (peut prendre une minute)…".into();
                self.panel_dirty = true;
                let p = self.proxy.clone();
                std::thread::spawn(move || {
                    let msg = match systools::create_restore_point() {
                        Ok(()) => "Point de restauration créé.".to_string(),
                        Err(e) => e,
                    };
                    let _ = p.send_event(Ev::System("restore".into(), json!(msg)));
                });
            }
            "sysOpen" => {
                let target = match m["v"].as_str().unwrap_or("") {
                    "storage" => "ms-settings:storagesense",
                    "apps" => "ms-settings:appsfeatures",
                    "startupapps" => "ms-settings:startupapps",
                    "power" => "ms-settings:powersleep",
                    "taskmgr" => "taskmgr.exe",
                    "cleanmgr" => "cleanmgr.exe",
                    "defender" => "windowsdefender:",
                    "update" => "ms-settings:windowsupdate",
                    _ => return,
                };
                systools::open_uri(target);
            }
            _ => {}
        }
    }

    pub(super) fn on_system_result(&mut self, kind: &str, v: Value) {
        self.sys.busy.clear();
        match kind {
            "scan" => {
                let total: u64 = v.as_array().map(|a| a.iter().map(|c| c["bytes"].as_u64().unwrap_or(0)).sum()).unwrap_or(0);
                self.sys.message = format!("{} récupérables au total. Coche ce que tu veux nettoyer.", human_size(total));
                self.sys.scan = Some(v);
            }
            "cleaned" => {
                self.sys.message = v.as_str().unwrap_or("").to_string();
                self.sys.scan = None;
            }
            _ => {
                let s = v.as_str().unwrap_or("").to_string();
                if !s.is_empty() || kind != "startup" {
                    self.sys.message = s;
                }
            }
        }
        self.panel_dirty = self.panel_kind == "system";
    }

    // ============================================================== Claude

    /// Démarre le serveur local si l'accès est activé, et écrit un nouveau jeton.
    pub(super) fn claude_sync(&mut self) {
        let on = self.settings.claude_enabled;
        self.claude.enabled.store(on, Ordering::SeqCst);
        if !on {
            let _ = std::fs::remove_file(self.paths.claude_token());
            while let Some(p) = self.claude.pending.pop_front() {
                let _ = p.reply.send(reply_err("L'accès Claude vient d'être désactivé."));
            }
            self.layout();
            return;
        }
        if self.claude.token.is_empty() {
            self.claude.token = super::sys::random_token();
        }
        let _ = std::fs::write(self.paths.claude_token(), &self.claude.token);
        if !self.claude.server {
            self.claude.server = true;
            claude::start_server(self.claude.token.clone(), self.claude.enabled.clone(), self.proxy.clone());
        }
    }

    fn claude_log(&mut self, tool: &str, target: &str, outcome: &str) {
        self.claude.log.push_front(json!({"ts": now_ms(), "tool": tool, "target": target, "outcome": outcome}));
        self.claude.log.truncate(40);
        if self.panel_kind == "claude" {
            self.panel_dirty = true;
        }
    }

    fn claude_blocked(&self, host: &str) -> bool {
        !host.is_empty() && self.settings.claude_blocked_sites.iter().any(|p| host_matches(host, p))
    }

    /// Onglet visé : celui demandé ou l'onglet actif — jamais un onglet privé.
    fn claude_tab(&self, args: &Value) -> Result<usize, String> {
        let i = match args["tab_id"].as_u64() {
            Some(id) => self.tabs.iter().position(|t| t.id as u64 == id).ok_or("Onglet introuvable : utilise list_tabs.")?,
            None => self.active,
        };
        let t = self.tabs.get(i).ok_or("Aucun onglet.")?;
        if t.private {
            return Err("Cet onglet est en navigation privée : Claude n'y a pas accès.".into());
        }
        Ok(i)
    }

    pub(super) fn on_claude(&mut self, req: ClaudeReq, reply: Sender<String>) {
        self.claude.last_call = Some(now_ms());
        let tool = req.tool.as_str();
        match tool {
            "list_tabs" => {
                let mut out = String::new();
                for (i, t) in self.tabs.iter().enumerate() {
                    if t.private {
                        continue;
                    }
                    out.push_str(&format!("[{}] {} — {}{}\n", t.id, if t.title.is_empty() { "(sans titre)" } else { &t.title }, t.url, if i == self.active { " (onglet actif)" } else { "" }));
                }
                if out.is_empty() {
                    out = "Aucun onglet accessible (les onglets privés sont invisibles pour Claude).".into();
                }
                self.claude_log(tool, "", "ok");
                let _ = reply.send(reply_ok(out));
            }
            "read_page" => {
                let i = match self.claude_tab(&req.args) {
                    Ok(i) => i,
                    Err(e) => {
                        let _ = reply.send(reply_err(e));
                        return;
                    }
                };
                let (id, url) = (self.tabs[i].id, self.tabs[i].url.clone());
                let host = host_of(&url);
                if self.claude_blocked(&host) {
                    self.claude_log(tool, &host, "refusé (site interdit)");
                    let _ = reply.send(reply_err(format!("Le site {host} est interdit à Claude par l'utilisateur.")));
                    return;
                }
                let Some(wv) = self.tabs[i].wv.as_ref() else {
                    let _ = reply.send(reply_err("Cet onglet est en veille : demande à l'utilisateur de l'afficher, ou utilise open_url."));
                    return;
                };
                let p = self.proxy.clone();
                wv2::exec(&wv.webview(), claude::EXTRACT_JS, move |res| {
                    let msg = match res.as_deref().and_then(|r| claude::format_page(r, id)) {
                        Some((text, labels)) => {
                            let _ = p.send_event(Ev::ClaudeLabels(id, labels));
                            reply_ok(text)
                        }
                        None => reply_err("Impossible de lire cette page."),
                    };
                    let _ = reply.send(msg);
                });
                self.claude_log(tool, &host, "lu");
            }
            "open_url" | "click" | "type_text" | "go_back" => {
                if !self.settings.claude_allow_actions {
                    self.claude_log(tool, "", "refusé (lecture seule)");
                    let _ = reply.send(reply_err("Mode lecture seule : l'utilisateur n'a pas autorisé Claude à agir dans le navigateur."));
                    return;
                }
                let new_tab = tool == "open_url" && req.args["new_tab"].as_bool().unwrap_or(true);
                let (tab_id, host, text) = if tool == "open_url" {
                    let url = to_url(req.args["url"].as_str().unwrap_or(""), &self.settings.search_engine);
                    let host = host_of(&url);
                    let mut tab_id = 0;
                    if !new_tab {
                        match self.claude_tab(&req.args) {
                            Ok(i) => tab_id = self.tabs[i].id,
                            Err(e) => {
                                let _ = reply.send(reply_err(e));
                                return;
                            }
                        }
                    }
                    (tab_id, host.clone(), format!("Claude veut ouvrir {}{}", if host.is_empty() { url.clone() } else { host }, if new_tab { " dans un nouvel onglet" } else { "" }))
                } else {
                    let i = match self.claude_tab(&req.args) {
                        Ok(i) => i,
                        Err(e) => {
                            let _ = reply.send(reply_err(e));
                            return;
                        }
                    };
                    let t = &self.tabs[i];
                    let host = host_of(&t.url);
                    let n = req.args["element"].as_u64().unwrap_or(0);
                    let label = self.claude.labels.get(&t.id).and_then(|m| m.get(&n)).cloned().unwrap_or_else(|| format!("l'élément [{n}]"));
                    let text = match tool {
                        "click" => format!("Claude veut cliquer sur {label} ({host})"),
                        "type_text" => {
                            let mut txt: String = req.args["text"].as_str().unwrap_or("").chars().take(40).collect();
                            if req.args["text"].as_str().map(|s| s.chars().count() > 40).unwrap_or(false) {
                                txt.push('…');
                            }
                            format!("Claude veut écrire « {txt} » dans {label} ({host}){}", if req.args["submit"].as_bool().unwrap_or(false) { " puis valider" } else { "" })
                        }
                        _ => format!("Claude veut revenir à la page précédente ({host})"),
                    };
                    (t.id, host, text)
                };
                if self.claude_blocked(&host) {
                    self.claude_log(tool, &host, "refusé (site interdit)");
                    let _ = reply.send(reply_err(format!("Le site {host} est interdit à Claude par l'utilisateur.")));
                    return;
                }
                let p = Pending { tool: tool.to_string(), args: req.args, tab_id, host: host.clone(), text, reply, deadline: Instant::now() + Duration::from_secs(90) };
                if !host.is_empty() && self.claude.allowed_hosts.contains(&host) {
                    self.claude_execute(p);
                } else {
                    self.claude.pending.push_back(p);
                    self.layout();
                    self.ui_dirty = true;
                    self.window.request_user_attention(Some(tao::window::UserAttentionType::Informational));
                }
            }
            _ => {
                let _ = reply.send(reply_err("Outil inconnu."));
            }
        }
    }

    pub(super) fn claude_answer(&mut self, answer: &str) {
        let Some(p) = self.claude.pending.pop_front() else { return };
        match answer {
            "allow" => self.claude_execute(p),
            "always" => {
                if !p.host.is_empty() {
                    self.claude.allowed_hosts.insert(p.host.clone());
                }
                self.claude_execute(p);
            }
            _ => {
                self.claude_log(&p.tool, &p.host, "refusé par toi");
                let _ = p.reply.send(reply_err("L'utilisateur a refusé cette action."));
            }
        }
        self.layout();
        self.ui_dirty = true;
    }

    pub(super) fn claude_timeouts(&mut self) {
        let now = Instant::now();
        let mut changed = false;
        while self.claude.pending.front().map(|p| p.deadline <= now).unwrap_or(false) {
            let p = self.claude.pending.pop_front().unwrap();
            self.claude_log(&p.tool, &p.host, "sans réponse");
            let _ = p.reply.send(reply_err("Pas de réponse de l'utilisateur : action annulée."));
            changed = true;
        }
        if changed {
            self.layout();
            self.ui_dirty = true;
        }
    }

    fn claude_execute(&mut self, p: Pending) {
        let host = p.host.clone();
        match p.tool.as_str() {
            "open_url" => {
                let url = to_url(p.args["url"].as_str().unwrap_or(""), &self.settings.search_engine);
                if p.args["new_tab"].as_bool().unwrap_or(true) {
                    self.open_tab(&url, false, true, true);
                } else if let Some(i) = self.tabs.iter().position(|t| t.id == p.tab_id) {
                    self.show_tab(i);
                    self.navigate(&url, false);
                }
                let _ = p.reply.send(reply_ok(format!("Ouvert : {url}. Utilise read_page pour lire la page.")));
            }
            "go_back" => {
                if let Some(wv) = self.tabs.iter().find(|t| t.id == p.tab_id).and_then(|t| t.wv.as_ref()) {
                    let _ = wv.go_back();
                }
                let _ = p.reply.send(reply_ok("Retour à la page précédente."));
            }
            tool @ ("click" | "type_text") => {
                let Some(wv) = self.tabs.iter().find(|t| t.id == p.tab_id).and_then(|t| t.wv.as_ref()) else {
                    let _ = p.reply.send(reply_err("Onglet fermé ou en veille."));
                    return;
                };
                let n = p.args["element"].as_u64().unwrap_or(0);
                let js = if tool == "click" {
                    claude::click_js(n)
                } else {
                    claude::type_js(n, p.args["text"].as_str().unwrap_or(""), p.args["submit"].as_bool().unwrap_or(false))
                };
                let reply = p.reply;
                wv2::exec(&wv.webview(), &js, move |res| {
                    let text = res.and_then(|r| serde_json::from_str::<String>(&r).ok()).unwrap_or_else(|| "Action exécutée.".into());
                    let _ = reply.send(if text.starts_with("Refusé") || text.starts_with("Élément introuvable") { reply_err(text) } else { reply_ok(text) });
                });
            }
            _ => {
                let _ = p.reply.send(reply_err("Outil inconnu."));
            }
        }
        self.claude_log(&p.tool, &host, "fait");
    }

    fn mcp_exe(&self) -> PathBuf {
        std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("rustngo-mcp.exe"))).unwrap_or_else(|| PathBuf::from("rustngo-mcp.exe"))
    }

    fn claude_config_path() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Claude").join("claude_desktop_config.json"))
    }

    pub(super) fn claude_data(&self) -> Value {
        let snippet = json!({"mcpServers": {"rustngo": {"command": self.mcp_exe().to_string_lossy()}}});
        let configured = Self::claude_config_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|v| !v["mcpServers"]["rustngo"].is_null())
            .unwrap_or(false);
        json!({
            "enabled": self.settings.claude_enabled,
            "actions": self.settings.claude_allow_actions,
            "blocked": self.settings.claude_blocked_sites,
            "snippet": serde_json::to_string_pretty(&snippet).unwrap_or_default(),
            "configured": configured,
            "configMsg": self.claude.config_msg,
            "lastCall": self.claude.last_call,
            "log": self.claude.log,
            "allowedHosts": self.claude.allowed_hosts.iter().collect::<Vec<_>>(),
            "mcpExists": self.mcp_exe().exists(),
        })
    }

    pub(super) fn on_claude_msg(&mut self, t: &str, _m: &Value) {
        match t {
            "claudeConfigure" => {
                self.claude.config_msg = match self.configure_claude_desktop() {
                    Ok(()) => "C'est fait. Quitte complètement l'appli Claude (icône près de l'horloge > Quitter) puis rouvre-la.".into(),
                    Err(e) => e,
                };
                self.panel_dirty = true;
            }
            "claudeForget" => {
                self.claude.allowed_hosts.clear();
                self.panel_dirty = true;
            }
            _ => {}
        }
    }

    /// Ajoute RustNgo à la configuration de l'appli Claude pour Windows (avec sauvegarde).
    fn configure_claude_desktop(&self) -> Result<(), String> {
        let path = Self::claude_config_path().ok_or("Dossier AppData introuvable.")?;
        let mut v: Value = match std::fs::read_to_string(&path) {
            Ok(t) if !t.trim().is_empty() => serde_json::from_str(&t).map_err(|_| "Le fichier de configuration de Claude existe mais n'est pas lisible : je n'y touche pas. Ajoute le bloc à la main.".to_string())?,
            _ => json!({}),
        };
        if !v.is_object() {
            return Err("Configuration de Claude inattendue : ajoute le bloc à la main.".into());
        }
        if path.exists() {
            let _ = std::fs::copy(&path, path.with_extension("json.bak"));
        }
        if !v["mcpServers"].is_object() {
            v["mcpServers"] = json!({});
        }
        v["mcpServers"]["rustngo"] = json!({"command": self.mcp_exe().to_string_lossy()});
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| format!("Écriture impossible : {e}"))
    }
}
