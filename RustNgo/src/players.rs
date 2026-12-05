//! Lecteurs vidéo intégrés (iframes des sites de streaming) : les reconnaître pour les montrer
//! séparément dans le bouclier et leur appliquer leurs propres règles.

/// (nom affiché, morceaux de nom de domaine qui le trahissent)
const PLAYERS: &[(&str, &[&str])] = &[
    ("Uqload", &["uqload"]),
    ("VOE", &["voe.sx", "voe-", "voeunbl", "voe."]),
    ("Filemoon", &["filemoon", "moonplayer", "kerapoxy"]),
    ("Doodstream", &["dood", "d000d", "d0000d", "do0od", "ds2play", "ds2video", "doply", "vidply"]),
    ("Netu", &["waaw", "netu", "hqq.", "younetu", "doplay"]),
    ("Uptostream", &["uptostream", "uptobox"]),
    ("Vidoza", &["vidoza"]),
    ("Upvid", &["upvid"]),
    ("Vidmoly", &["vidmoly", "ansembed"]),
    ("Earnvids", &["earnvids", "minochinos", "vidhide", "filelions", "streamhg", "dhtpre", "smoothpre"]),
    ("Sendvid", &["sendvid"]),
    ("Streamtape", &["streamtape", "strtape", "tapecontent"]),
    ("Mixdrop", &["mixdrop", "mxdrop", "m1xdrop"]),
    ("StreamWish", &["streamwish", "swdyu", "wishembed", "hlswish", "flaswish"]),
    ("LuluStream", &["lulustream", "luluvdo", "luluvid"]),
    ("Sibnet", &["sibnet"]),
    ("Dailymotion", &["dailymotion", "dai.ly"]),
    ("OK.ru", &["ok.ru"]),
];

/// Nom du lecteur hébergé sur ce domaine, s'il est connu.
pub fn name_of(host: &str) -> Option<&'static str> {
    let h = host.to_ascii_lowercase();
    PLAYERS.iter().find(|(_, keys)| keys.iter().any(|k| h.contains(k))).map(|(n, _)| *n)
}

/// Un lecteur vu dans un onglet : son adresse, ce qu'il a chargé et ce qui a été bloqué.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub host: String,
    pub url: String,
    pub name: Option<&'static str>,
    pub requests: u32,
    pub blocked: u32,
    /// exemples de requêtes bloquées : (type, adresse)
    pub samples: Vec<(String, String)>,
}

/// Au plus 12 lecteurs par page et 40 exemples par lecteur (le rapport reste lisible).
pub const MAX_PLAYERS: usize = 12;
pub const MAX_SAMPLES: usize = 40;

/// Note une iframe chargée par la page. Renvoie vrai si c'est un lecteur pas encore vu.
pub fn note_frame(list: &mut Vec<Seen>, host: &str, url: &str) -> bool {
    if let Some(p) = list.iter_mut().find(|p| p.host == host) {
        p.url = url.to_string();
        return false;
    }
    if list.len() >= MAX_PLAYERS {
        return false;
    }
    list.push(Seen { host: host.to_string(), url: url.to_string(), name: name_of(host), ..Default::default() });
    true
}

/// Note une requête faite depuis une iframe (`source_host`) et son sort.
pub fn note_request(list: &mut [Seen], source_host: &str, kind: &str, url: &str, blocked: bool) {
    let Some(p) = list.iter_mut().find(|p| p.host == source_host || source_host.ends_with(&format!(".{}", p.host))) else { return };
    p.requests += 1;
    if blocked {
        p.blocked += 1;
        if p.samples.len() < MAX_SAMPLES {
            p.samples.push((kind.to_string(), url.chars().take(300).collect()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(name_of("uqload.vc"), Some("Uqload"));
        assert_eq!(name_of("voe.sx"), Some("VOE"));
        assert_eq!(name_of("dood.wf"), Some("Doodstream"));
        assert_eq!(name_of("waaw.to"), Some("Netu"));
        assert_eq!(name_of("minochinos.com"), Some("Earnvids"));
        assert_eq!(name_of("megankiddifference.com"), None);
        assert_eq!(name_of("www.youtube.com"), None);
    }

    #[test]
    fn tracking() {
        let mut l = Vec::new();
        assert!(note_frame(&mut l, "uqload.vc", "https://uqload.vc/embed-a.html"));
        assert!(!note_frame(&mut l, "uqload.vc", "https://uqload.vc/embed-b.html"));
        note_request(&mut l, "uqload.vc", "script", "https://uqload.vc/player/jw8/jwplayer.js", false);
        note_request(&mut l, "uqload.vc", "script", "https://pgo99.com/1/abc", true);
        note_request(&mut l, "m71.uqload.vc", "image", "https://ads.example/x.gif", true);
        note_request(&mut l, "autre.com", "script", "https://autre.com/x.js", true);
        assert_eq!((l[0].requests, l[0].blocked, l[0].samples.len()), (3, 2, 2));
        assert_eq!(l[0].url, "https://uqload.vc/embed-b.html");
    }
}
