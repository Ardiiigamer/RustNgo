// Banc d'essai : bulles où il reste de l'encre non lue (image brute BGRA + lignes d'une page d'étude).
// cargo run --example bulles -- image.bgra page.json sortie_prefixe
use rustngo::scans::{self, Line};
use serde_json::Value;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let raw = std::fs::read(&a[0]).unwrap();
    let w = u32::from_le_bytes(raw[0..4].try_into().unwrap()) as usize;
    let h = u32::from_le_bytes(raw[4..8].try_into().unwrap()) as usize;
    let px = &raw[8..];
    let lines: Vec<Line> = match std::fs::read_to_string(&a[1]).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        Some(v) => serde_json::from_value(v["lines"].clone()).unwrap_or_default(),
        None => Vec::new(),
    };
    let img = scans::Img { w, h, px };
    let t = std::time::Instant::now();
    let found = scans::missed_bubbles(&img, &lines, 4);
    println!("{} bulle(s) en {} ms", found.len(), t.elapsed().as_millis());
    for (k, m) in found.iter().enumerate() {
        println!("  {:?} taille {} encre {}", m.r, m.size, m.ink);
        let (cw, ch) = (m.r[2] - m.r[0], m.r[3] - m.r[1]);
        let mut out = Vec::with_capacity(8 + cw * ch * 4);
        out.extend_from_slice(&(cw as u32).to_le_bytes());
        out.extend_from_slice(&(ch as u32).to_le_bytes());
        for y in m.r[1]..m.r[3] {
            for x in m.r[0]..m.r[2] {
                if m.covers(x, y) {
                    out.extend_from_slice(&px[(y * w + x) * 4..(y * w + x) * 4 + 4]);
                } else {
                    out.extend_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        std::fs::write(format!("{}-{k}.bgra", a[2]), out).unwrap();
    }
}
