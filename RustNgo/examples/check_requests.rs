// Outil de diagnostic : quelles requêtes d'une page le moteur bloquerait-il ?
// cargo run --example check_requests -- <dossier listes> <requests.json> <url de la page>
use std::path::Path;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = Path::new(&a[1]);
    let mut texts = vec![include_str!("../assets/builtin-filters.txt").to_string()];
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().map(|x| x == "txt").unwrap_or(false) {
            texts.push(std::fs::read_to_string(&p).unwrap());
        }
    }
    let engine = rustngo::filters::build_engine(&texts);
    let reqs: Vec<(String, String)> = serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
    let page = &a[3];
    let hosts: std::collections::HashSet<String> = rustngo::filters::blocked_hosts(&texts).into_iter().collect();
    let mut blocked = vec![];
    for (url, ty) in &reqs {
        let t = match ty.as_str() { "xhr" => "xmlhttprequest", "document" => "sub_frame", "stylesheet" => "stylesheet", x => x };
        let host = url.split('/').nth(2).unwrap_or("");
        let host_hit = hosts.iter().any(|h| host == h || host.ends_with(&format!(".{h}")));
        if rustngo::filters::should_block(&engine, url, page, t) || host_hit {
            println!("BLOQUÉ [{t}]{} {}", if host_hit { " (hôte entier)" } else { "" }, url.chars().take(140).collect::<String>());
            blocked.push(url.clone());
        }
    }
    std::fs::write("/tmp/uqpage/blocked.json", serde_json::to_string(&blocked).unwrap()).unwrap();
    println!("--- scriptlets injectés sur la page :");
    println!("{}", rustngo::filters::scriptlets_for(&engine, page).map(|s| s.chars().take(3000).collect::<String>()).unwrap_or_default());
    println!("--- cosmétique :");
    println!("{}", rustngo::filters::cosmetic_script(&engine, page).map(|s| s.chars().take(800).collect::<String>()).unwrap_or_default());
}
