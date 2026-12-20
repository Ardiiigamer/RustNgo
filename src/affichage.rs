//! Affichage sous Linux : réglages du moteur WebKitGTK choisis avant son démarrage.
//!
//! Le rendu accéléré de WebKitGTK (partage d'images DMA-BUF avec la carte graphique) se passe mal
//! avec certains pilotes, surtout le pilote NVIDIA propriétaire : fenêtre blanche, saccades,
//! arrêt au démarrage sous Wayland (« Error 71 »). Ces réglages passent par des variables
//! d'environnement lues une seule fois, au démarrage de GTK et des processus de WebKit.
//!
//! Modes (réglage `linux_display`) :
//! - `auto` : rien de changé, sauf avec le pilote NVIDIA propriétaire (rendu DMA-BUF coupé,
//!   et « explicit sync » NVIDIA coupée sous Wayland) ;
//! - `compat` : rendu DMA-BUF coupé (le plus souvent suffisant, un peu moins rapide) ;
//! - `nogpu` : plus de composition accélérée du tout (le plus sûr, le plus lent) ;
//! - `x11` : session Wayland ouverte à travers XWayland (seulement si XWayland est là).
//!
//! Si un lancement s'arrête avant d'afficher sa première page, le suivant prend un mode plus sûr
//! (voir [`effective`]). Une variable déjà fixée par l'utilisateur n'est jamais remplacée.

/// Ce que RustNgo sait de la machine au démarrage.
#[derive(Clone, Copy, Debug, Default)]
pub struct Machine {
    /// session Wayland (et GTK pas déjà forcé sur X11)
    pub wayland: bool,
    /// XWayland disponible (variable DISPLAY présente)
    pub xwayland: bool,
    /// pilote NVIDIA propriétaire chargé
    pub nvidia: bool,
}

pub const DMABUF: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
pub const COMPOSITING: &str = "WEBKIT_DISABLE_COMPOSITING_MODE";
pub const NV_SYNC: &str = "__NV_DISABLE_EXPLICIT_SYNC";
pub const BACKEND: &str = "GDK_BACKEND";

/// Variables à fixer et explication pour le journal.
/// `is_set` dit si une variable est déjà fixée (par l'utilisateur) : elle est alors laissée telle quelle.
pub fn plan(mode: &str, m: Machine, is_set: &dyn Fn(&str) -> bool) -> (Vec<(&'static str, &'static str)>, String) {
    let mut vars: Vec<(&'static str, &'static str)> = Vec::new();
    let mut why: Vec<&str> = Vec::new();
    match mode {
        "nogpu" => {
            vars.push((COMPOSITING, "1"));
            vars.push((DMABUF, "1"));
            why.push("sans accélération graphique");
        }
        "compat" => {
            vars.push((DMABUF, "1"));
            why.push("mode compatible (rendu DMA-BUF coupé)");
        }
        "x11" if m.wayland && m.xwayland => {
            vars.push((BACKEND, "x11"));
            why.push("à travers XWayland");
        }
        "x11" if m.wayland => why.push("XWayland absent : affichage Wayland gardé"),
        _ => {
            if m.nvidia {
                vars.push((DMABUF, "1"));
                if m.wayland {
                    vars.push((NV_SYNC, "1"));
                }
                why.push("pilote NVIDIA : rendu DMA-BUF coupé");
            }
        }
    }
    vars.retain(|(k, _)| !is_set(k));
    vars.dedup();
    let session = if m.wayland { "Wayland" } else { "X11" };
    let what = if why.is_empty() { "réglages d'origine".to_string() } else { why.join(", ") };
    (vars, format!("affichage {session} : {what}"))
}

/// Mode le plus sûr après `mode` quand ce dernier n'a pas permis d'afficher une page.
pub fn safer(mode: &str) -> &'static str {
    match mode {
        "compat" | "nogpu" => "nogpu",
        _ => "compat",
    }
}

/// Mode à utiliser au démarrage. `last` : mode du lancement précédent s'il s'est arrêté avant
/// d'afficher une page (sa marque est restée), `None` s'il s'est bien passé.
pub fn effective(chosen: &str, last: Option<&str>) -> String {
    let chosen = if chosen.is_empty() { "auto" } else { chosen };
    match last {
        Some(prev) => safer(prev.trim()).to_string(),
        None => chosen.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> bool {
        false
    }

    #[test]
    fn rien_de_change_sans_raison() {
        let (v, why) = plan("auto", Machine { wayland: true, xwayland: true, ..Default::default() }, &none);
        assert!(v.is_empty());
        assert!(why.contains("Wayland"));
    }

    #[test]
    fn nvidia_sous_wayland() {
        let (v, _) = plan("auto", Machine { wayland: true, nvidia: true, ..Default::default() }, &none);
        assert_eq!(v, vec![(DMABUF, "1"), (NV_SYNC, "1")]);
        let (v, _) = plan("auto", Machine { nvidia: true, ..Default::default() }, &none);
        assert_eq!(v, vec![(DMABUF, "1")]);
    }

    #[test]
    fn variable_de_l_utilisateur_gardee() {
        let (v, _) = plan("auto", Machine { wayland: true, nvidia: true, ..Default::default() }, &|k| k == DMABUF);
        assert_eq!(v, vec![(NV_SYNC, "1")]);
    }

    #[test]
    fn x11_seulement_avec_xwayland() {
        let (v, _) = plan("x11", Machine { wayland: true, xwayland: true, ..Default::default() }, &none);
        assert_eq!(v, vec![(BACKEND, "x11")]);
        let (v, why) = plan("x11", Machine { wayland: true, ..Default::default() }, &none);
        assert!(v.is_empty() && why.contains("XWayland absent"));
        // déjà sous X11 : rien à faire
        assert!(plan("x11", Machine::default(), &none).0.is_empty());
    }

    #[test]
    fn demarrage_rate_puis_mode_sur() {
        assert_eq!(effective("auto", None), "auto");
        assert_eq!(effective("", None), "auto");
        // lancement en automatique arrêté avant la première page : mode compatible
        assert_eq!(effective("auto", Some("auto")), "compat");
        // encore raté en compatible : sans accélération
        assert_eq!(effective("auto", Some("compat")), "nogpu");
        assert_eq!(effective("nogpu", Some("nogpu")), "nogpu");
        assert_eq!(effective("x11", Some("x11")), "compat");
        assert_eq!(safer("auto"), "compat");
        assert_eq!(safer("compat"), "nogpu");
        let (v, _) = plan("nogpu", Machine::default(), &none);
        assert_eq!(v, vec![(COMPOSITING, "1"), (DMABUF, "1")]);
    }
}
