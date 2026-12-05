use std::time::Instant;
fn main() {
    let dir = std::path::Path::new("/tmp/lists");
    let fetch = |url: &str, dest: &std::path::Path| {
        let name = url.rsplit('/').next().unwrap();
        std::fs::copy(dir.join(name), dest).is_ok()
    };
    let out = std::env::temp_dir().join("rustngo-bench");
    let t = Instant::now();
    let r = rustngo::filters::update(&out, Some(&fetch), true);
    println!("lists ok {} / bytes {} / build {:?}", r.lists_ok, r.rules_bytes, t.elapsed());
    let size = std::fs::metadata(out.join("engine-cookies.bin")).unwrap().len();
    let t = Instant::now();
    let e = rustngo::filters::load_cached(&out, true).unwrap();
    println!("cache {} Ko, load {:?}", size / 1024, t.elapsed());
    let cases = [
        ("https://securepubads.g.doubleclick.net/tag/js/gpt.js", "https://www.lemonde.fr/", "script"),
        ("https://www.googletagmanager.com/gtm.js?id=GTM-X", "https://www.leboncoin.fr/", "script"),
        ("https://static.criteo.net/js/ld/publishertag.js", "https://www.20minutes.fr/", "script"),
        ("https://www.lemonde.fr/bucket/app.js", "https://www.lemonde.fr/", "script"),
        ("https://rr3---sn-a.googlevideo.com/videoplayback?x=1", "https://www.youtube.com/", "media"),
        ("https://www.youtube.com/youtubei/v1/player", "https://www.youtube.com/", "xmlhttprequest"),
    ];
    let t = Instant::now();
    for (u, s, ty) in cases { println!("{:5} {}", rustngo::filters::should_block(&e, u, s, ty), u); }
    let n = 10000; let t2 = Instant::now();
    for _ in 0..n { rustngo::filters::should_block(&e, cases[3].0, cases[3].1, "script"); }
    println!("check: {:?} par requête ({:?})", t2.elapsed() / n, t.elapsed());
    let js = rustngo::filters::cosmetic_script(&e, "https://www.20minutes.fr/").unwrap_or_default();
    println!("cosmétique 20minutes: {} octets", js.len());
}
