//! Client du traducteur local (rustngo-traducteur.exe) : processus à part, lancé au premier besoin,
//! qui s'arrête de lui-même après un long moment sans demande. Les modèles manquants sont
//! téléchargés en arrière-plan la première fois qu'une langue en a besoin.

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Choix du service : Google d'abord puis local, local seulement, ou Google seulement.
pub const AUTO: u8 = 0;
pub const LOCAL_ONLY: u8 = 1;
pub const ONLINE_ONLY: u8 = 2;

pub fn mode_of(s: &str) -> u8 {
    match s {
        "local" => LOCAL_ONLY,
        "online" => ONLINE_ONLY,
        _ => AUTO,
    }
}

struct Proc {
    child: Child,
    stdin: ChildStdin,
}

pub struct Local {
    exe: PathBuf,
    proc: Mutex<Option<Proc>>,
    waiters: Arc<Mutex<HashMap<u64, Sender<Value>>>>,
    next: AtomicU64,
    downloading: Arc<Mutex<HashSet<String>>>,
    /// le moteur ne peut pas démarrer sur ce PC (bibliothèque manquante) : raison
    broken: Mutex<Option<String>>,
    pub mode: Arc<AtomicU8>,
    log: Arc<dyn Fn(String) + Send + Sync>,
}

impl Local {
    pub fn new(mode: Arc<AtomicU8>, log: Arc<dyn Fn(String) + Send + Sync>) -> Local {
        let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("rustngo-traducteur.exe"))).unwrap_or_default();
        Local {
            exe,
            proc: Mutex::new(None),
            waiters: Arc::new(Mutex::new(HashMap::new())),
            next: AtomicU64::new(1),
            downloading: Arc::new(Mutex::new(HashSet::new())),
            broken: Mutex::new(None),
            mode,
            log,
        }
    }

    pub fn mode(&self) -> u8 {
        self.mode.load(Ordering::Relaxed)
    }

    fn spawn(&self) -> Result<Proc, String> {
        // nouvelle version du traducteur déposée à côté (il ne tourne pas encore : on peut la mettre en place)
        let fresh = self.exe.with_file_name("rustngo-traducteur.new.exe");
        if fresh.exists() && (!self.exe.exists() || std::fs::remove_file(&self.exe).is_ok()) {
            if std::fs::rename(&fresh, &self.exe).is_ok() {
                (self.log)("traducteur local : nouvelle version installée".into());
            }
        }
        let mut cmd = Command::new(&self.exe);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // pas de fenêtre
        }
        let mut child = cmd.spawn().map_err(|e| format!("lancement impossible ({e})"))?;
        let stdin = child.stdin.take().ok_or("entrée indisponible")?;
        let stdout = child.stdout.take().ok_or("sortie indisponible")?;
        let waiters = self.waiters.clone();
        let log = self.log.clone();
        let (ready_tx, ready_rx) = channel::<Value>();
        std::thread::Builder::new()
            .name("traducteur".into())
            .spawn(move || {
                let mut ready = Some(ready_tx);
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                    let id = v["id"].as_u64().unwrap_or(0);
                    if id == 0 {
                        if let Some(r) = ready.take() {
                            let _ = r.send(v);
                        }
                        continue;
                    }
                    if v.get("progress").is_some() {
                        if v["progress"].as_i64().unwrap_or(0) % 25 == 0 {
                            log(format!("traducteur local : modèle {} téléchargé à {} %", v["model"].as_str().unwrap_or("?"), v["progress"]));
                        }
                        continue;
                    }
                    if let Some(tx) = waiters.lock().ok().and_then(|mut w| w.remove(&id)) {
                        let _ = tx.send(v);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let ready = ready_rx.recv_timeout(Duration::from_secs(30)).map_err(|_| "le traducteur ne répond pas".to_string())?;
        if ready["ok"].as_bool() != Some(true) {
            let why = ready["error"].as_str().unwrap_or("démarrage impossible").to_string();
            let _ = child.kill();
            return Err(why);
        }
        Ok(Proc { child, stdin })
    }

    /// Envoie une demande et attend la réponse.
    fn request(&self, mut msg: Value, timeout: Duration) -> Option<Value> {
        if !self.exe.is_file() {
            return None;
        }
        if let Ok(b) = self.broken.lock() {
            if b.is_some() {
                return None;
            }
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        msg["id"] = json!(id);
        let (tx, rx) = channel::<Value>();
        {
            let mut p = self.proc.lock().ok()?;
            let alive = p.as_mut().map(|x| matches!(x.child.try_wait(), Ok(None))).unwrap_or(false);
            if !alive {
                match self.spawn() {
                    Ok(np) => *p = Some(np),
                    Err(why) => {
                        (self.log)(format!("traducteur local indisponible : {why}"));
                        if why.contains("ONNX") {
                            if let Ok(mut b) = self.broken.lock() {
                                *b = Some(why);
                            }
                        }
                        return None;
                    }
                }
            }
            self.waiters.lock().ok()?.insert(id, tx);
            let pr = p.as_mut()?;
            if writeln!(pr.stdin, "{msg}").and_then(|_| pr.stdin.flush()).is_err() {
                *p = None;
                return None;
            }
        }
        let r = rx.recv_timeout(timeout).ok();
        if r.is_none() {
            if let Ok(mut w) = self.waiters.lock() {
                w.remove(&id);
            }
        }
        r
    }

    /// Télécharge un modèle en arrière-plan (une seule fois à la fois par modèle).
    fn fetch(self: &Arc<Self>, model: &str) {
        let Ok(mut d) = self.downloading.lock() else { return };
        if !d.insert(model.to_string()) {
            return;
        }
        drop(d);
        (self.log)(format!("traducteur local : téléchargement du modèle {model} (une seule fois, ~110 Mo)"));
        let me = self.clone();
        let model = model.to_string();
        let _ = std::thread::Builder::new().name("modele".into()).spawn(move || {
            let r = me.request(json!({"op": "download", "models": [model]}), Duration::from_secs(1800));
            match r {
                Some(v) if v["ok"].as_bool() == Some(true) => (me.log)(format!("traducteur local : modèle {model} prêt")),
                Some(v) => (me.log)(format!("traducteur local : téléchargement de {model} impossible ({})", v["error"].as_str().unwrap_or("?"))),
                None => (me.log)(format!("traducteur local : téléchargement de {model} sans réponse")),
            }
            if let Ok(mut d) = me.downloading.lock() {
                d.remove(&model);
            }
        });
    }

    /// Prépare le modèle le plus utile dès que la traduction sert : anglais → langue de l'interface.
    pub fn warm(self: &Arc<Self>) {
        if self.mode() == ONLINE_ONLY || !self.exe.is_file() {
            return;
        }
        let me = self.clone();
        let _ = std::thread::Builder::new().name("traducteur-prep".into()).spawn(move || {
            if let Some(v) = me.request(json!({"op": "status"}), Duration::from_secs(60)) {
                let want = match rustngo::scans::target() {
                    rustngo::scans::Target::Fr => Some("en-fr"),
                    rustngo::scans::Target::Zh => Some("en-zh"),
                    _ => None,
                };
                if let Some(m) = want.filter(|m| v["models"][*m].as_bool() == Some(false)) {
                    me.fetch(m);
                }
            }
        });
    }

    /// Traduit sur le PC. `src` : "auto", "en", "ko", "ja", "zh"…
    /// Renvoie pour chaque texte la traduction (None : déjà dans la langue de l'interface) et la langue détectée.
    pub fn translate(self: &Arc<Self>, src: &str, texts: &[&str]) -> Option<(Vec<Option<String>>, String)> {
        // vers la langue d'arrivée : français, anglais ou chinois (pas de modèle pour le turc)
        let target = rustngo::scans::target();
        if !target.offline() {
            return None;
        }
        let tgt = target.code();
        let r = self.request(json!({"op": "translate", "src": src, "tgt": tgt, "texts": texts}), Duration::from_secs(120))?;
        if r["ok"].as_bool() == Some(true) {
            // traducteur d'avant la 0.6.1 (mis à jour seulement avec l'archive complète) : il ignore la
            // langue demandée et traduit en français ; sa réponse ne sert donc que pour le français
            if r["tgt"].as_str().unwrap_or("fr") != tgt {
                (self.log)(format!("traducteur local : version trop ancienne pour traduire vers « {tgt} » (installer l'archive complète de RustNgo)"));
                return None;
            }
            let out: Vec<Option<String>> = r["out"].as_array()?.iter().map(|x| x.as_str().map(|s| s.to_string())).collect();
            return (out.len() == texts.len()).then(|| (out, r["src"].as_str().unwrap_or("").to_string()));
        }
        // modèle manquant : téléchargé en arrière-plan, les bulles attendront le prochain essai
        let err = r["error"].as_str().unwrap_or("");
        if let Some(m) = err.strip_prefix("modèle ").and_then(|x| x.strip_suffix(" absent")) {
            self.fetch(m);
        } else {
            (self.log)(format!("traducteur local : {err}"));
        }
        None
    }
}
