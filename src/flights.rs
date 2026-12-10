//! Vols intégrés : appels à l'API de données d'Aviasales (Travelpayouts) et alertes de prix.
//!
//! La page « Vols » (ui/vols.html) affiche les résultats ; ce module, commun à Windows et
//! Android, garde la partie sensible côté RustNgo : seules deux requêtes de l'API sont
//! permises, chaque paramètre est vérifié, et la clé personnelle part dans l'en-tête
//! `X-Access-Token` (jamais dans la page ni dans l'adresse).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Données enregistrées (fichier vols.json) : clé, identifiant partenaire, alertes.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Store {
    /// clé en clair, seulement en mémoire sous Windows (sur le disque : `token_protected`)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub token: String,
    /// clé chiffrée pour le compte Windows de l'utilisateur (DPAPI), en base64
    #[serde(skip_serializing_if = "String::is_empty")]
    pub token_protected: String,
    pub marker: String,
    /// numéro du projet Travelpayouts (« trs ») : avec l'identifiant, liens partenaires officiels
    pub trs: String,
    pub alerts: Vec<Value>,
    /// dernière vérification des alertes (ms)
    pub checked: u64,
}

impl Store {
    /// Ce que la page peut savoir : la clé elle-même n'en sort jamais.
    pub fn public(&self) -> Value {
        json!({"hasToken": !self.token.is_empty(), "marker": self.marker, "trs": self.trs, "alerts": self.alerts, "checked": self.checked})
    }
    /// Faut-il revérifier les alertes ?
    pub fn due(&self, now_ms: u64) -> bool {
        !self.token.is_empty() && !self.alerts.is_empty() && now_ms.saturating_sub(self.checked) >= CHECK_EVERY_MS
    }
}

pub const API_BASE: &str = "https://api.travelpayouts.com/aviasales/v3/";
/// Intervalle entre deux vérifications des alertes
pub const CHECK_EVERY_MS: u64 = 6 * 3600 * 1000;
/// Nombre maximal d'alertes suivies
pub const MAX_ALERTS: usize = 20;

const PATHS: &[&str] = &["prices_for_dates", "grouped_prices"];
const PARAMS: &[&str] = &[
    "origin", "destination", "departure_at", "return_at", "one_way", "direct", "market", "limit", "page", "sorting", "unique",
    "currency", "group_by", "trip_duration",
];

/// Clé API Travelpayouts : lettres et chiffres (32 caractères en pratique).
pub fn valid_token(t: &str) -> bool {
    (16..=64).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Identifiant partenaire (« marker ») : facultatif, uniquement des chiffres.
pub fn valid_marker(m: &str) -> bool {
    m.is_empty() || (m.len() <= 12 && m.bytes().all(|b| b.is_ascii_digit()))
}

/// Numéro du projet Travelpayouts (« trs ») : facultatif, uniquement des chiffres.
pub fn valid_project(p: &str) -> bool {
    valid_marker(p)
}

/// Lettres, chiffres, tirets (dates) et soulignés (« departure_at »).
fn valid_value(v: &str) -> bool {
    !v.is_empty() && v.len() <= 16 && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Adresse d'une requête demandée par la page. Refuse toute requête ou tout paramètre
/// qui ne figure pas dans la liste, et toute valeur autre que lettres, chiffres et tirets.
pub fn api_url(path: &str, params: &Value) -> Result<String, String> {
    if !PATHS.contains(&path) {
        return Err(format!("requête non permise : {path}"));
    }
    let obj = params.as_object().ok_or("paramètres invalides")?;
    let mut q = Vec::new();
    for (k, v) in obj {
        if !PARAMS.contains(&k.as_str()) {
            return Err(format!("paramètre non permis : {k}"));
        }
        let s = match v {
            Value::String(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            Value::Null => continue,
            _ => return Err(format!("valeur invalide pour {k}")),
        };
        if !valid_value(&s) {
            return Err(format!("valeur invalide pour {k}"));
        }
        q.push(format!("{k}={s}"));
    }
    if !obj.contains_key("currency") {
        q.push("currency=eur".into());
    }
    Ok(format!("{API_BASE}{path}?{}", q.join("&")))
}

/// Requête de contrôle de la clé (un seul résultat, trajet très demandé).
pub fn token_check_url() -> String {
    format!("{API_BASE}prices_for_dates?origin=PAR&destination=LON&limit=1&currency=eur")
}

/// Prix le plus bas d'une réponse (liste de `prices_for_dates` ou objet de `grouped_prices`).
pub fn cheapest(body: &str) -> Option<f64> {
    let v: Value = serde_json::from_str(body).ok()?;
    if v.get("success").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let data = v.get("data")?;
    let items: Vec<&Value> = match data {
        Value::Array(a) => a.iter().collect(),
        Value::Object(o) => o.values().collect(),
        _ => return None,
    };
    items
        .iter()
        .filter_map(|it| it.get("price").and_then(Value::as_f64))
        .filter(|p| *p > 0.0)
        .min_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

/// Requête de vérification d'une alerte : le vol le moins cher pour ce trajet et ces dates.
pub fn alert_url(alert: &Value) -> Option<String> {
    let ret = s(alert, "return_at");
    let mut p = json!({
        "origin": s(alert, "origin"),
        "destination": s(alert, "destination"),
        "departure_at": s(alert, "departure_at"),
        "sorting": "price",
        "limit": 5,
        "one_way": ret.is_empty(),
        "currency": "eur",
    });
    if !ret.is_empty() {
        p["return_at"] = json!(ret);
    }
    if alert.get("direct").and_then(Value::as_bool) == Some(true) {
        p["direct"] = json!(true);
    }
    let market = s(alert, "market");
    if !market.is_empty() {
        p["market"] = json!(market);
    }
    api_url("prices_for_dates", &p).ok()
}

/// Requêtes à faire pour les alertes : (identifiant, adresse).
pub fn alert_requests(alerts: &[Value]) -> Vec<(String, String)> {
    alerts
        .iter()
        .take(MAX_ALERTS)
        .filter_map(|a| Some((s(a, "id").to_string(), alert_url(a)?)))
        .filter(|(id, _)| !id.is_empty())
        .collect()
}

fn euros(p: f64) -> String {
    format!("{} €", p.round() as i64)
}

/// Applique les résultats (identifiant, réponse brute) aux alertes et renvoie les messages
/// de baisse de prix à montrer. Une alerte se déclenche quand le prix baisse d'au moins 1 €
/// par rapport au dernier relevé, ou passe sous le prix voulu (`target`).
pub fn apply_results(alerts: &mut [Value], results: &[(String, Option<String>)], now_ms: u64) -> Vec<String> {
    let mut msgs = Vec::new();
    for (id, body) in results {
        let Some(alert) = alerts.iter_mut().find(|a| s(a, "id") == id) else { continue };
        alert["checked"] = json!(now_ms);
        let Some(price) = body.as_deref().and_then(cheapest) else { continue };
        let prev = alert.get("price").and_then(Value::as_f64);
        let target = alert.get("target").and_then(Value::as_f64);
        let route = format!("{} → {}", s(alert, "from"), s(alert, "to"));
        let route = if route.trim() == "→" { format!("{} → {}", s(alert, "origin"), s(alert, "destination")) } else { route };
        if let Some(prev) = prev {
            if price <= prev - 1.0 {
                msgs.push(format!("{route} : {} (−{})", euros(price), euros(prev - price)));
            } else if let Some(t) = target {
                if price <= t && prev > t {
                    msgs.push(format!("{route} : {} (sous votre prix de {})", euros(price), euros(t)));
                }
            }
            alert["trend"] = json!(price - prev);
        }
        if alert.get("first").and_then(Value::as_f64).is_none() {
            alert["first"] = json!(prev.unwrap_or(price));
        }
        let low = alert.get("low").and_then(Value::as_f64).unwrap_or(price).min(price);
        alert["low"] = json!(low);
        alert["price"] = json!(price);
    }
    msgs
}

/// Message unique pour la barre d'information.
pub fn notice(msgs: &[String]) -> Option<String> {
    match msgs.len() {
        0 => None,
        1 => Some(format!("✈ Baisse de prix : {}", msgs[0])),
        n => Some(format!("✈ Baisse de prix : {} — et {} autre{}", msgs[0], n - 1, if n > 2 { "s" } else { "" })),
    }
}

/// Garde la liste d'alertes saine : objets seulement, identifiant présent, au plus MAX_ALERTS.
pub fn sanitize_alerts(v: &Value) -> Vec<Value> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter(|x| x.is_object() && !s(x, "id").is_empty() && s(x, "id").len() <= 80)
                .take(MAX_ALERTS)
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// Adresse à ouvrir depuis la page Vols : seulement du https.
pub fn safe_open_url(url: &str) -> bool {
    url.starts_with("https://") && url.len() < 2048 && !url.chars().any(|c| c.is_control() || c == ' ')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_building() {
        let u = api_url("prices_for_dates", &json!({"origin": "LYS", "destination": "BCN", "departure_at": "2027-01", "one_way": true, "limit": 30})).unwrap();
        assert!(u.starts_with("https://api.travelpayouts.com/aviasales/v3/prices_for_dates?"));
        assert!(u.contains("origin=LYS") && u.contains("one_way=true") && u.contains("limit=30") && u.contains("currency=eur"));
        assert!(!u.contains("token"));
        // requêtes et paramètres hors liste refusés
        assert!(api_url("../v1/prices/cheap", &json!({})).is_err());
        assert!(api_url("prices_for_dates", &json!({"token": "x"})).is_err());
        assert!(api_url("prices_for_dates", &json!({"origin": "LYS&token=evil"})).is_err());
        assert!(api_url("prices_for_dates", &json!({"origin": ["LYS"]})).is_err());
        let g = api_url("grouped_prices", &json!({"origin": "LYS", "destination": "BCN", "group_by": "departure_at", "currency": "eur", "x": null}));
        assert!(g.is_err()); // « x » n'est pas permis, même vide
        let g = api_url("grouped_prices", &json!({"origin": "LYS", "destination": "BCN", "group_by": "departure_at", "currency": "eur", "market": null})).unwrap();
        assert_eq!(g.matches("currency").count(), 1);
        assert!(!g.contains("market"));
    }

    #[test]
    fn tokens() {
        assert!(valid_token("0123456789abcdef0123456789abcdef"));
        assert!(!valid_token("court"));
        assert!(!valid_token("0123456789abcdef0123456789abcde\n"));
        assert!(valid_marker("") && valid_marker("123456") && !valid_marker("12a"));
        assert!(valid_project("") && valid_project("584651") && !valid_project("58&u=x"));
    }

    #[test]
    fn cheapest_prices() {
        let list = r#"{"success":true,"data":[{"price":89,"link":"/search/x"},{"price":45.5},{"price":0}],"currency":"eur"}"#;
        assert_eq!(cheapest(list), Some(45.5));
        let grouped = r#"{"success":true,"data":{"2027-01-10":{"price":70},"2027-01-11":{"price":52}}}"#;
        assert_eq!(cheapest(grouped), Some(52.0));
        assert_eq!(cheapest(r#"{"success":true,"data":[]}"#), None);
        assert_eq!(cheapest(r#"{"success":false,"data":[{"price":10}]}"#), None);
        assert_eq!(cheapest("Unauthorized"), None);
    }

    #[test]
    fn alerts_flow() {
        let mut alerts = sanitize_alerts(&json!([
            {"id": "a", "origin": "LYS", "destination": "BCN", "from": "Lyon", "to": "Barcelone", "departure_at": "2027-01", "price": 60},
            {"id": "b", "origin": "GVA", "destination": "LIS", "departure_at": "2027-02-14", "return_at": "2027-02-21", "price": 120, "target": 100, "direct": true},
            {"id": "c", "origin": "NCE", "destination": "ORY", "departure_at": "2027-03", "price": 40},
            "intrus", {"pas": "d'identifiant"}
        ]));
        assert_eq!(alerts.len(), 3);
        let reqs = alert_requests(&alerts);
        assert_eq!(reqs.len(), 3);
        assert!(reqs[1].1.contains("return_at=2027-02-21") && reqs[1].1.contains("one_way=false") && reqs[1].1.contains("direct=true"));
        assert!(reqs[0].1.contains("one_way=true"));
        let results = vec![
            ("a".to_string(), Some(r#"{"success":true,"data":[{"price":48}]}"#.to_string())),
            ("b".to_string(), Some(r#"{"success":true,"data":[{"price":99}]}"#.to_string())),
            ("c".to_string(), Some(r#"{"success":true,"data":[{"price":44}]}"#.to_string())),
        ];
        let msgs = apply_results(&mut alerts, &results, 1000);
        assert_eq!(msgs.len(), 2, "{msgs:?}");
        assert!(msgs[0].starts_with("Lyon → Barcelone : 48 €"), "{}", msgs[0]);
        assert!(msgs[1].contains("GVA → LIS : 99 €"));
        assert_eq!(alerts[0]["price"], json!(48.0));
        assert_eq!(alerts[0]["first"], json!(60.0));
        assert_eq!(alerts[2]["trend"], json!(4.0));
        assert_eq!(alerts[2]["checked"], json!(1000));
        assert!(notice(&msgs).unwrap().contains("et 1 autre"));
        // pas de réponse : l'alerte garde son prix
        let msgs = apply_results(&mut alerts, &[("a".to_string(), None)], 2000);
        assert!(msgs.is_empty());
        assert_eq!(alerts[0]["price"], json!(48.0));
    }

    #[test]
    fn open_urls() {
        assert!(safe_open_url("https://www.aviasales.com/search/LYS1001BCN1?marker=1"));
        assert!(!safe_open_url("javascript:alert(1)"));
        assert!(!safe_open_url("http://example.com"));
    }
}
