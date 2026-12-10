//! Voix de l'appareil pour la lecture à voix haute, quand la page n'a pas de voix pour la langue
//! (WebKitGTK sous Linux) : espeak-ng, sinon speech-dispatcher (spd-say). Sous Windows, les pages ont
//! toujours les voix de Windows et ce module n'est pas utilisé.

use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Engine {
    Espeak,
    SpdSay,
}

fn in_path(cmd: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

fn engine() -> Option<Engine> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    if in_path("espeak-ng") {
        Some(Engine::Espeak)
    } else if in_path("spd-say") {
        Some(Engine::SpdSay)
    } else {
        None
    }
}

/// Une voix de l'appareil est-elle installée ?
pub fn available() -> bool {
    engine().is_some()
}

/// Langue sûre pour la ligne de commande (deux lettres).
fn clean_lang(l: &str) -> String {
    let l: String = l.chars().take(2).filter(|c| c.is_ascii_lowercase()).collect();
    if l.len() == 2 {
        l
    } else {
        "fr".into()
    }
}

#[derive(Default, Clone)]
pub struct Speaker {
    child: Arc<Mutex<Option<Child>>>,
    gen: Arc<AtomicU64>,
}

impl Speaker {
    /// Lit `text` ; `done(ok)` est appelé quand la voix a fini (`ok` faux si elle n'a pas pu parler),
    /// mais pas si elle a été arrêtée ou remplacée.
    pub fn say(&self, text: &str, lang: &str, rate: f64, done: impl FnOnce(bool) + Send + 'static) {
        self.stop();
        let Some(engine) = engine() else { return };
        let text: String = text.chars().filter(|c| !c.is_control() || *c == '\n').take(20_000).collect();
        let lang = clean_lang(lang);
        let rate = if rate.is_finite() { rate.clamp(0.5, 2.5) } else { 1.0 };
        let mut cmd = match engine {
            Engine::Espeak => {
                let mut c = Command::new("espeak-ng");
                c.args(["-v", &lang, "-s", &((175.0 * rate) as u32).to_string(), "--"]).arg(&text);
                c
            }
            Engine::SpdSay => {
                let mut c = Command::new("spd-say");
                c.args(["-w", "-l", &lang, "-r", &(((rate - 1.0) * 100.0).clamp(-100.0, 100.0) as i32).to_string(), "--"]).arg(&text);
                c
            }
        };
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let Ok(child) = cmd.spawn() else {
            done(false);
            return;
        };
        let me = self.gen.fetch_add(1, Ordering::SeqCst) + 1;
        *self.child.lock().unwrap() = Some(child);
        let (slot, gen) = (self.child.clone(), self.gen.clone());
        let _ = std::thread::Builder::new().name("voix".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_millis(80));
            if gen.load(Ordering::SeqCst) != me {
                return;
            }
            let mut g = slot.lock().unwrap();
            let Some(c) = g.as_mut() else { return };
            match c.try_wait() {
                Ok(None) => continue,
                Ok(Some(st)) => {
                    *g = None;
                    drop(g);
                    if gen.load(Ordering::SeqCst) == me {
                        done(st.success());
                    }
                    return;
                }
                Err(_) => return,
            }
        });
    }

    pub fn stop(&self) {
        self.gen.fetch_add(1, Ordering::SeqCst);
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
            if engine() == Some(Engine::SpdSay) {
                // speech-dispatcher continue la phrase en cours : on l'arrête aussi
                let _ = Command::new("spd-say").arg("-S").stdout(Stdio::null()).stderr(Stdio::null()).status();
            }
        }
    }
}

#[cfg(test)]
mod essais {
    use super::clean_lang;

    #[test]
    fn langue_sure() {
        assert_eq!(clean_lang("fr"), "fr");
        assert_eq!(clean_lang("en-US"), "en");
        assert_eq!(clean_lang("-x"), "fr");
        assert_eq!(clean_lang(""), "fr");
    }
}
