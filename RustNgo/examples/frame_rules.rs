// Affiche les règles injectées dans le cadre d'un lecteur : cargo run --example frame_rules -- <dossier listes> <url>...
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut texts = vec![include_str!("../assets/builtin-filters.txt").to_string()];
    for e in std::fs::read_dir(&a[1]).unwrap() {
        let p = e.unwrap().path();
        if p.extension().map(|x| x == "txt").unwrap_or(false) { texts.push(std::fs::read_to_string(&p).unwrap()); }
    }
    let engine = rustngo::filters::build_engine(&texts);
    for (i, url) in a[2..].iter().enumerate() {
        let js = rustngo::filters::frame_script(&engine, url).unwrap_or_default();
        std::fs::write(format!("/tmp/frame{i}.js"), &js).unwrap();
        let scriptlets = rustngo::filters::scriptlets_for(&engine, url).map(|s| s.len()).unwrap_or(0);
        println!("{url} : script {} octets (correctifs {} octets)", js.len(), scriptlets);
    }
}
