//! Statistiques du bloqueur : combien de pubs, pisteurs et fenêtres surgissantes ont été bloqués, jour
//! par jour, et quels domaines reviennent le plus. Tout reste sur l'appareil. En navigation privée,
//! les éléments bloqués sont comptés mais leurs domaines ne sont jamais notés.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Taille moyenne retenue pour estimer les données évitées (scripts, images et vidéos de pub, pisteurs).
pub const AVG_BYTES: u64 = 30 * 1024;
const KEEP_DAYS: usize = 90;
const MAX_DOMAINS: usize = 600;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Day {
    /// AAAA-MM-JJ (heure locale)
    pub day: String,
    /// requêtes bloquées dans les pages (pubs, pisteurs)
    pub ads: u64,
    /// fenêtres surgissantes bloquées
    pub popups: u64,
    /// connexions coupées par le filtre réseau
    pub net: u64,
}

impl Day {
    pub fn total(&self) -> u64 {
        self.ads + self.popups + self.net
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Ad,
    Popup,
    Net,
}

#[derive(Serialize, Deserialize, Debug, Default, Clone)]
#[serde(default)]
pub struct BlockStats {
    /// premier jour compté
    pub since: String,
    /// total depuis le début (les jours au-delà de 90 sont oubliés, pas le total)
    pub total: u64,
    pub popups: u64,
    pub days: Vec<Day>,
    pub domains: HashMap<String, u64>,
    #[serde(skip)]
    pub dirty: bool,
}

/// Numéro du jour (jours depuis le 1er janvier 1970) d'une date AAAA-MM-JJ.
pub fn day_number(d: &str) -> Option<i64> {
    let b = d.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: i64 = d[0..4].parse().ok()?;
    let m: i64 = d[5..7].parse().ok()?;
    let dd: i64 = d[8..10].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&dd) {
        return None;
    }
    // algorithme « days from civil » (calendrier grégorien)
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + dd - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Date AAAA-MM-JJ d'un numéro de jour.
pub fn day_string(n: i64) -> String {
    let z = n + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

impl BlockStats {
    /// Ajoute `n` éléments bloqués aujourd'hui (`day` = AAAA-MM-JJ). `domain` : None en navigation privée.
    pub fn add(&mut self, day: &str, kind: Kind, n: u64, domain: Option<&str>) {
        if n == 0 || day_number(day).is_none() {
            return;
        }
        if self.since.is_empty() {
            self.since = day.to_string();
        }
        if self.days.last().map(|d| d.day.as_str()) != Some(day) {
            // jour plus ancien que le dernier noté (horloge changée) : compté avec le dernier
            if self.days.last().is_none_or(|d| d.day.as_str() < day) {
                self.days.push(Day { day: day.to_string(), ..Default::default() });
            }
        }
        let d = self.days.last_mut().expect("jour ajouté");
        match kind {
            Kind::Ad => d.ads += n,
            Kind::Popup => {
                d.popups += n;
                self.popups += n;
            }
            Kind::Net => d.net += n,
        }
        self.total += n;
        if let Some(dm) = domain.filter(|x| !x.is_empty() && x.len() <= 100) {
            *self.domains.entry(dm.to_ascii_lowercase()).or_insert(0) += n;
            if self.domains.len() > MAX_DOMAINS {
                self.trim_domains();
            }
        }
        if self.days.len() > KEEP_DAYS {
            let extra = self.days.len() - KEEP_DAYS;
            self.days.drain(..extra);
        }
        self.dirty = true;
    }

    fn trim_domains(&mut self) {
        let mut v: Vec<(String, u64)> = self.domains.drain().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v.truncate(MAX_DOMAINS * 2 / 3);
        self.domains = v.into_iter().collect();
    }

    pub fn reset(&mut self) {
        *self = BlockStats { dirty: true, ..Default::default() };
    }

    fn sum_since(&self, today: i64, days: i64) -> u64 {
        self.days.iter().filter(|d| day_number(&d.day).is_some_and(|n| n > today - days && n <= today)).map(Day::total).sum()
    }

    /// Résumé affiché : aujourd'hui, 7 et 30 derniers jours, total, graphique des 14 derniers jours,
    /// domaines les plus bloqués, estimation des données évitées.
    pub fn summary(&self, today: &str) -> Value {
        let t = day_number(today).unwrap_or(0);
        let chart: Vec<Value> = (0..14)
            .rev()
            .map(|i| {
                let ds = day_string(t - i);
                let n = self.days.iter().find(|d| d.day == ds).map(Day::total).unwrap_or(0);
                json!({"day": ds, "n": n})
            })
            .collect();
        let mut top: Vec<(&String, &u64)> = self.domains.iter().collect();
        top.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        json!({
            "today": self.sum_since(t, 1), "week": self.sum_since(t, 7), "month": self.sum_since(t, 30),
            "total": self.total, "popups": self.popups, "since": self.since,
            "bytes": self.total.saturating_mul(AVG_BYTES),
            "chart": chart,
            "top": top.into_iter().take(12).map(|(d, n)| json!([d, n])).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn dates() {
        for d in ["1970-01-01", "2000-02-29", "2026-12-10", "2028-03-01"] {
            assert_eq!(day_string(day_number(d).unwrap()), d);
        }
        assert_eq!(day_number("1970-01-02"), Some(1));
        assert_eq!(day_number("2026-13-01"), None);
        assert_eq!(day_number("hier"), None);
    }

    #[test]
    fn comptage_et_resume() {
        let mut s = BlockStats::default();
        s.add("2026-12-01", Kind::Ad, 10, Some("DoubleClick.net"));
        s.add("2026-12-09", Kind::Popup, 1, None);
        s.add("2026-12-10", Kind::Ad, 5, Some("doubleclick.net"));
        s.add("2026-12-10", Kind::Net, 3, Some("criteo.com"));
        s.add("2026-12-10", Kind::Ad, 2, None);
        let v = s.summary("2026-12-10");
        assert_eq!(v["today"], 10);
        assert_eq!(v["week"], 11);
        assert_eq!(v["month"], 21);
        assert_eq!(v["total"], 21);
        assert_eq!(v["popups"], 1);
        assert_eq!(v["since"], "2026-12-01");
        assert_eq!(v["top"][0], json!(["doubleclick.net", 15]));
        assert_eq!(v["chart"].as_array().unwrap().len(), 14);
        assert_eq!(v["chart"][13], json!({"day": "2026-12-10", "n": 10}));
        // trop de domaines : seuls les plus fréquents restent
        for i in 0..700 {
            s.add("2026-12-10", Kind::Ad, 1, Some(&format!("d{i}.example")));
        }
        assert!(s.domains.len() <= MAX_DOMAINS);
        assert_eq!(s.domains["doubleclick.net"], 15);
        s.reset();
        assert_eq!(s.summary("2026-12-10")["total"], 0);
    }
}
