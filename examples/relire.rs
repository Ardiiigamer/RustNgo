// Banc d'essai du texte seul : relit les lignes enregistrées dans le dossier d'étude avec le code actuel
// (regroupement en bulles, nettoyage de la lecture, bruit écarté), sans image ni traduction.
// cargo run --example relire -- page1.json page2.json …
use rustngo::scans::{self, Lang, Line};
use serde_json::Value;

fn main() {
    for f in std::env::args().skip(1) {
        let info: Value = match std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str(&t).ok()) {
            Some(v) => v,
            None => continue,
        };
        let lang = info["result"]["lang"].as_str().and_then(Lang::from_code).unwrap_or(Lang::En);
        let lines: Vec<Line> = match serde_json::from_value(info["lines"].clone()) {
            Ok(l) => l,
            Err(_) => continue,
        };
        let blocks = scans::group(&lines, lang);
        if blocks.is_empty() {
            continue;
        }
        let mut sizes: Vec<f32> = blocks.iter().map(|b| b.size).collect();
        sizes.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let page = sizes[sizes.len() / 2];
        println!("== {f}");
        for b in &blocks {
            let tag = if scans::noise(lang, b, page) { "BRUIT" } else { "     " };
            println!("{tag} {}", b.text.replace('\n', " "));
        }
    }
}
