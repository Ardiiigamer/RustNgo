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
        let kept: Vec<scans::Block> = blocks.iter().filter(|b| !scans::noise(lang, b, page)).cloned().collect();
        for b in &blocks {
            let tag = if scans::noise(lang, b, page) { "BRUIT" } else { "     " };
            println!("{tag} {}", b.text.replace('\n', " "));
        }
        if std::env::var("RELIRE_DEBUG").is_ok() {
            for w in kept.windows(2) {
                let t = w[0].text.trim();
                if !t.ends_with(['.', '!', '?', '…', '"', ')']) {
                    println!("SUITE? {:?} [y={} h={} x={} w={} s={}]  ⟶  {:?} [y={} x={} w={} s={}]", t, w[0].y as i32, w[0].h as i32, w[0].x as i32, w[0].w as i32, w[0].size as i32, w[1].text.trim(), w[1].y as i32, w[1].x as i32, w[1].w as i32, w[1].size as i32);
                }
            }
        }
        for c in scans::chains(lang, &kept) {
            if c.len() > 1 {
                let parts: Vec<String> = c.iter().map(|i| format!("{} [y={} h={} s={}]", kept[*i].text.replace('\n', " "), kept[*i].y as i32, kept[*i].h as i32, kept[*i].size as i32)).collect();
                println!("PHRASE {}", parts.join("  ⟶  "));
            }
        }
    }
}
