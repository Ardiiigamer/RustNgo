// Démo hors Windows de la traduction de scans : lignes lues (fournies) → bulles → style → adaptation.
// cargo run --example scan_demo -- image.bgra largeur hauteur lignes.json traductions.json > reponse.json
use rustngo::scans::{self, Lang, Line};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let px = std::fs::read(&a[1]).unwrap();
    let (w, h): (usize, usize) = (a[2].parse().unwrap(), a[3].parse().unwrap());
    let lines: Vec<Line> = serde_json::from_str(&std::fs::read_to_string(&a[4]).unwrap()).unwrap();
    let tr: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&a[5]).unwrap()).unwrap();
    let blocks = scans::group(&lines, Lang::Ko);
    let mut sizes: Vec<f32> = blocks.iter().map(|b| b.size).collect();
    sizes.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let page = sizes[sizes.len() / 2];
    let img = scans::Img { w, h, px: &px };
    let ko: Vec<String> = tr["ko"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().replace(' ', "")).collect();
    let mut out = Vec::new();
    for b in &blocks {
        let st = scans::analyze(&img, b, page);
        let k = b.text.replace(' ', "");
        let google = ko.iter().position(|s| *s == k).map(|i| tr["seul"][i].as_str().unwrap().to_string()).unwrap_or_else(|| b.text.clone());
        let t = scans::adapt(Lang::Ko, &b.text, &google, &st.kind, None);
        eprintln!("{:<10} bulle={} {:?} → {}", st.kind, st.bubble, b.text, t.fr);
        out.push(serde_json::json!({"x": b.x, "y": b.y, "w": b.w, "h": b.h, "vertical": b.vertical, "size": b.size, "src": b.text, "raw": t.raw, "fr": t.fr, "from": t.from, "style": st}));
    }
    println!("{}", serde_json::json!({"ok": true, "lang": "ko", "w": w, "h": h, "lines": lines.len(), "blocks": out}));
}
