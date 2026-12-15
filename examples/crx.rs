//! Outil de développement : décompresse des paquets .crx téléchargés et affiche ce que RustNgo en lit.
//! `cargo run --example crx -- fichier.crx identifiant [fichier2.crx identifiant2 …]`
fn main() {
    for (f, id) in std::env::args().skip(1).collect::<Vec<_>>().chunks(2).map(|c| (c[0].clone(), c[1].clone())) {
        let data = std::fs::read(&f).unwrap();
        let (zip, key) = rustngo::extensions::crx_parts(&data).unwrap();
        let kid = key.as_ref().map(|k| rustngo::extensions::id_of_key(k));
        let dir = std::env::temp_dir().join(format!("crx-{id}"));
        let n = rustngo::extensions::unpack(zip, &dir).unwrap();
        let m = rustngo::extensions::read_manifest(&dir).unwrap();
        println!("{id}: clé→{kid:?} ok={} fichiers={n} nom={:?} v{} popup={:?} options={:?} icône={:?}", kid.as_deref() == Some(id.as_str()), m.name, m.version, m.popup, m.options, m.icon);
    }
}
