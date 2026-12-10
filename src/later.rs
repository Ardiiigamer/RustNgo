//! « Lire plus tard » : un article gardé sur l'appareil (son texte, mis en forme par le mode lecture),
//! pour le lire même sans connexion. Les images restent sur leur site : elles s'affichent seulement
//! quand il y a une connexion.
//!
//! La page de lecture est fabriquée ici, sans aucun script (politique de sécurité qui les interdit) :
//! le texte de l'article y est toujours échappé.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_ITEMS: usize = 300;
const MAX_BLOCKS: usize = 4000;
const MAX_TEXT: usize = 2_000_000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Block {
    /// h (titre), p, li, q (citation), pre (code), img, cap (légende)
    pub k: String,
    /// texte, ou adresse de l'image
    pub t: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Article {
    pub id: String,
    pub url: String,
    pub title: String,
    pub site: String,
    pub byline: String,
    pub ts: u64,
    pub words: usize,
    pub blocks: Vec<Block>,
}

/// Ce que montre la liste (sans le texte).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Meta {
    pub id: String,
    pub url: String,
    pub title: String,
    pub site: String,
    pub ts: u64,
    pub words: usize,
    pub read: bool,
}

#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct Later {
    pub items: Vec<Meta>,
}

fn web_url(u: &str) -> bool {
    (u.starts_with("https://") || u.starts_with("http://")) && u.len() <= 4000 && !u.contains(char::is_whitespace)
}

fn clean(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n').take(n).collect::<String>().trim().to_string()
}

pub fn id_for(url: &str) -> String {
    Sha256::digest(url.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn valid_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|c| c.is_ascii_hexdigit())
}

/// Article envoyé par la page (mode lecture) : vérifié et borné avant d'être gardé.
pub fn from_page(v: &Value, now: u64) -> Option<Article> {
    let url = v["url"].as_str().unwrap_or("").split('#').next().unwrap_or("").to_string();
    if !web_url(&url) {
        return None;
    }
    let mut total = 0;
    let mut blocks = Vec::new();
    for b in v["blocks"].as_array()?.iter().take(MAX_BLOCKS) {
        let k = b["k"].as_str().unwrap_or("");
        if !matches!(k, "h" | "p" | "li" | "q" | "pre" | "img" | "cap") {
            continue;
        }
        let t = b["t"].as_str().unwrap_or("");
        let t = if k == "img" {
            if !web_url(t) {
                continue;
            }
            t.to_string()
        } else {
            let t = clean(t, 50_000);
            if t.is_empty() {
                continue;
            }
            t
        };
        total += t.len();
        if total > MAX_TEXT {
            break;
        }
        blocks.push(Block { k: k.to_string(), t });
    }
    let words: usize = blocks.iter().filter(|b| b.k != "img").map(|b| b.t.split_whitespace().count()).sum();
    if words < 40 {
        return None;
    }
    let host = url.split('/').nth(2).unwrap_or("").trim_start_matches("www.").to_string();
    Some(Article {
        id: id_for(&url),
        title: clean(v["title"].as_str().unwrap_or(""), 300),
        site: Some(clean(v["site"].as_str().unwrap_or(""), 100)).filter(|s| !s.is_empty()).unwrap_or(host),
        byline: clean(v["byline"].as_str().unwrap_or(""), 200),
        url,
        ts: now,
        words,
        blocks,
    })
}

impl Later {
    fn file(dir: &Path, id: &str) -> PathBuf {
        dir.join(format!("{id}.json"))
    }

    /// Garde l'article (un article déjà gardé à la même adresse est remplacé). Faux si l'écriture échoue.
    pub fn add(&mut self, dir: &Path, a: &Article) -> bool {
        if !valid_id(&a.id) || fs::create_dir_all(dir).is_err() {
            return false;
        }
        let Ok(body) = serde_json::to_vec(a) else { return false };
        if fs::write(Self::file(dir, &a.id), body).is_err() {
            return false;
        }
        self.items.retain(|m| m.id != a.id);
        self.items.insert(0, Meta { id: a.id.clone(), url: a.url.clone(), title: a.title.clone(), site: a.site.clone(), ts: a.ts, words: a.words, read: false });
        while self.items.len() > MAX_ITEMS {
            if let Some(old) = self.items.pop() {
                let _ = fs::remove_file(Self::file(dir, &old.id));
            }
        }
        true
    }

    pub fn get(dir: &Path, id: &str) -> Option<Article> {
        if !valid_id(id) {
            return None;
        }
        serde_json::from_slice(&fs::read(Self::file(dir, id)).ok()?).ok()
    }

    pub fn remove(&mut self, dir: &Path, id: &str) {
        if valid_id(id) {
            let _ = fs::remove_file(Self::file(dir, id));
        }
        self.items.retain(|m| m.id != id);
    }

    pub fn mark_read(&mut self, id: &str) -> bool {
        match self.items.iter_mut().find(|m| m.id == id && !m.read) {
            Some(m) => {
                m.read = true;
                true
            }
            None => false,
        }
    }
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

/// Page de lecture hors ligne (aucun script, texte échappé).
pub fn render_html(a: &Article, saved_on: &str) -> String {
    let mut body = String::new();
    let mut list = false;
    for b in &a.blocks {
        if b.k != "li" && list {
            body.push_str("</ul>");
            list = false;
        }
        let t = esc(&b.t);
        match b.k.as_str() {
            "h" => body.push_str(&format!("<h2>{t}</h2>")),
            "li" => {
                if !list {
                    body.push_str("<ul>");
                    list = true;
                }
                body.push_str(&format!("<li>{t}</li>"));
            }
            "q" => body.push_str(&format!("<blockquote>{t}</blockquote>")),
            "pre" => body.push_str(&format!("<pre>{t}</pre>")),
            "img" => body.push_str(&format!("<img src=\"{t}\" alt=\"\" loading=\"lazy\" referrerpolicy=\"no-referrer\">")),
            "cap" => body.push_str(&format!("<p class=\"cap\">{t}</p>")),
            _ => body.push_str(&format!("<p>{t}</p>")),
        }
    }
    if list {
        body.push_str("</ul>");
    }
    let minutes = (a.words / 230).max(1);
    let meta = [a.byline.as_str(), &crate::i18n::trf("{} min de lecture", &[&minutes]), &crate::i18n::trf("gardé le {}", &[&saved_on])].iter().filter(|s| !s.is_empty()).map(|s| esc(s)).collect::<Vec<_>>().join(" · ");
    format!(
        r#"<!doctype html><html lang="{lang}"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src https: http: data:; style-src 'unsafe-inline'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title><style>
:root{{color-scheme:light dark;--bg:#fbfaf7;--fg:#1d1f23;--mu:#6b7280;--bd:#e6e2d8}}
@media (prefers-color-scheme:dark){{:root{{--bg:#17181b;--fg:#d9dade;--mu:#8b9099;--bd:#2c2f35}}}}
html{{background:var(--bg);color:var(--fg)}}
body{{max-width:720px;margin:0 auto;padding:28px 20px 90px;font:20px/1.65 Georgia,"Iowan Old Style","Palatino Linotype",serif}}
.site{{font:13px system-ui,"Segoe UI",sans-serif;color:var(--mu);border-bottom:1px solid var(--bd);padding-bottom:10px;margin-bottom:18px;overflow-wrap:anywhere}}
.meta{{font:13px system-ui,"Segoe UI",sans-serif;color:var(--mu)}}
h1{{font-size:1.7em;line-height:1.2;margin:.3em 0 .5em}}h2{{font-size:1.25em;margin:1.4em 0 .5em}}
p{{margin:0 0 1em}}.cap{{color:var(--mu);font-size:.85em}}
img{{max-width:100%;height:auto;border-radius:6px;margin:.6em 0}}
blockquote{{margin:1em 0;padding:.2em 1em;border-left:3px solid var(--bd);color:var(--mu)}}
pre{{overflow:auto;background:rgba(127,127,127,.12);padding:10px;border-radius:8px;font-size:.8em;white-space:pre-wrap}}
</style></head><body><div class="site">{site} — {url}</div><div class="meta">{meta}</div><h1>{title}</h1>{body}</body></html>"#,
        title = esc(if a.title.is_empty() { &a.site } else { &a.title }),
        site = esc(&a.site),
        url = esc(&a.url),
        lang = crate::i18n::current().code(),
    )
}

#[cfg(test)]
mod essais {
    use super::*;
    use serde_json::json;

    fn page() -> Value {
        let long = "Les abeilles de la ville produisent beaucoup de miel cette année grâce au printemps doux. ".repeat(6);
        json!({"url": "https://journal.example/abeilles#haut", "title": "Les <abeilles>", "site": "", "byline": "Par Léa",
            "blocks": [
                {"k": "p", "t": long},
                {"k": "img", "t": "javascript:alert(1)"},
                {"k": "img", "t": "https://journal.example/ruche.jpg"},
                {"k": "script", "t": "alert(1)"},
                {"k": "li", "t": "un"}, {"k": "li", "t": "deux"},
                {"k": "p", "t": "<img src=x onerror=alert(1)>"},
            ]})
    }

    #[test]
    fn article_verifie_et_page_sans_script() {
        let a = from_page(&page(), 1).unwrap();
        assert_eq!(a.url, "https://journal.example/abeilles");
        assert_eq!(a.site, "journal.example");
        assert_eq!(a.blocks.len(), 5, "image javascript: et bloc inconnu retirés");
        let h = render_html(&a, "10/12/2026");
        assert!(h.contains("Les &lt;abeilles&gt;"));
        assert!(h.contains("&lt;img src=x onerror=alert(1)&gt;"));
        assert!(!h.contains("<script") && h.contains("default-src 'none'"));
        assert!(h.contains("<ul><li>un</li><li>deux</li></ul>"));
        // trop court : refusé
        assert!(from_page(&json!({"url": "https://a/", "blocks": [{"k": "p", "t": "court"}]}), 1).is_none());
        assert!(from_page(&json!({"url": "file:///etc/passwd", "blocks": []}), 1).is_none());
    }

    #[test]
    fn garder_relire_retirer() {
        let dir = std::env::temp_dir().join(format!("rustngo-plus-tard-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut l = Later::default();
        let a = from_page(&page(), 5).unwrap();
        assert!(l.add(&dir, &a));
        assert!(l.add(&dir, &a), "même adresse : remplacé, pas doublé");
        assert_eq!(l.items.len(), 1);
        assert_eq!(Later::get(&dir, &a.id).unwrap().blocks.len(), 5);
        assert!(Later::get(&dir, "../../etc/passwd").is_none());
        assert!(l.mark_read(&a.id) && !l.mark_read(&a.id));
        l.remove(&dir, &a.id);
        assert!(l.items.is_empty() && Later::get(&dir, &a.id).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
