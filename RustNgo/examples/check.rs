fn main() {
    let e = rustngo::filters::load_cached(std::path::Path::new("/tmp/rustngo-bench"), true).unwrap();
    for (u, t) in [("https://paupsoborofoow.net/tag.min.js","script"),("https://mc.yandex.ru/metrika/tag.js","script")] {
        println!("{} {:?}", u, rustngo::filters::decide(&e, u, "https://v2.papadustream.city/", t));
    }
    let set = rustngo::filters::popup_domains(&[std::fs::read_to_string("/tmp/lists/filters.txt").unwrap()]);
    println!("popup list contient paupsoborofoow.net: {}", rustngo::filters::is_popup_domain(&set, "paupsoborofoow.net"));
}
