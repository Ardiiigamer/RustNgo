// Banc d'essai hors Windows : rejoue une page du dossier d'étude (lignes lues par Windows + image)
// avec le code actuel (bulles, style, adaptation). Les traductions Google viennent d'un fichier cache ;
// celles qui manquent sont listées sur stdout (code de sortie 3) pour être complétées.
// cargo run --example etude -- page.json page.bgra cache.json > resultat.json
use rustngo::scans::{self, Lang, Line};
use serde_json::{json, Value};
use std::collections::HashMap;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let info: Value = serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
    let px = std::fs::read(&a[2]).unwrap();
    let cache: HashMap<String, String> = std::fs::read_to_string(&a[3]).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let lang = info["result"]["lang"].as_str().and_then(Lang::from_code).unwrap_or(Lang::En);
    let (w, h) = (info["result"]["w"].as_u64().unwrap() as usize, info["result"]["h"].as_u64().unwrap() as usize);
    let lines: Vec<Line> = serde_json::from_value(info["lines"].clone()).unwrap();
    let blocks = scans::group(&lines, lang);
    if blocks.is_empty() {
        println!("{}", json!({"ok": true, "lang": lang.code(), "w": w, "h": h, "lines": lines.len(), "blocks": []}));
        return;
    }
    let mut sizes: Vec<f32> = blocks.iter().map(|b| b.size).collect();
    sizes.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let page = sizes[sizes.len() / 2];
    let blocks: Vec<scans::Block> = blocks.into_iter().filter(|b| !scans::noise(lang, b, page)).collect();
    let img = scans::Img { w, h, px: &px };
    let mut missing = Vec::new();
    let mut out = Vec::new();
    let styles = scans::analyze_page(&img, &blocks, page);
    for (bi, b) in blocks.iter().enumerate() {
        let st = styles[bi].clone();
        let prepared = scans::sentence_case(lang, &b.text);
        let (prot, terms) = scans::protect(lang, &prepared);
        let q = prot.replace('\n', " ");
        let raw = if scans::short(lang, &b.text).is_some() {
            String::new()
        } else {
            match cache.get(&q) {
                Some(r) if terms.is_empty() => r.clone(),
                Some(r) => scans::restore(r, &terms).unwrap_or_else(|| cache.get(&prepared).cloned().unwrap_or_default()),
                None => {
                    missing.push(q.clone());
                    if !terms.is_empty() {
                        missing.push(prepared.clone());
                    }
                    String::new()
                }
            }
        };
        let t = if raw.is_empty() {
            match scans::short(lang, &b.text) {
                Some(s) => scans::Translated { raw: String::new(), fr: scans::typo(&s), from: "maison".into() },
                None => scans::Translated { raw: String::new(), fr: String::new(), from: "?".into() },
            }
        } else {
            scans::adapt(lang, &b.text, &raw, &st.kind, None)
        };
        eprintln!("{:<9} bulle={:<5} gras={:<5} {:?} → {}", st.kind, st.bubble, st.bold, b.text, t.fr);
        out.push(json!({"x": b.x, "y": b.y, "w": b.w, "h": b.h, "vertical": b.vertical, "size": b.size, "src": b.text, "raw": t.raw, "fr": t.fr, "from": t.from, "style": st}));
    }
    if !missing.is_empty() {
        println!("{}", json!({"missing": missing}));
        std::process::exit(3);
    }
    println!("{}", json!({"ok": true, "lang": lang.code(), "w": w, "h": h, "lines": lines.len(), "blocks": out}));
}
