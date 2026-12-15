//! Outil de développement : scriptlets que le bloqueur injecterait sur une page.
//! `cargo run --example scriptlets -- <adresse> <liste.txt>…` (les fichiers « ublock-… » sont des listes de confiance)
fn main() {
    let mut args = std::env::args().skip(1);
    let url = args.next().expect("adresse");
    let (mut texts, mut trusted) = (vec![], vec![]);
    for f in args {
        let name = std::path::Path::new(&f).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        texts.push(std::fs::read_to_string(&f).expect("liste"));
        trusted.push(rustngo::filters::is_trusted_list(&name));
    }
    let e = rustngo::filters::build_engine_with(&texts, &trusted);
    print!("{}", rustngo::filters::scriptlets_for(&e, &url).unwrap_or_default());
}
