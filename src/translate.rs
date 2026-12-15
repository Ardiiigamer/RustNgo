//! Traduction de textes dans la langue de l'interface (français d'abord), quelle que soit leur langue :
//! texte des pages et sous-titres.
//! Ce module prépare les demandes à Google, lit ses réponses (langue détectée comprise) et
//! démonte puis remonte les fichiers de sous-titres (WebVTT, SRT, ASS/SSA) sans toucher aux temps
//! ni aux styles. L'envoi réseau est fait par l'application.

use crate::scans::{self, Lang};

pub fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

/// Langue vers laquelle on traduit (celle de l'interface).
pub fn target() -> &'static str {
    crate::scans::target().google()
}

/// Le texte est-il déjà dans la langue cible ? (`lang` : langue détectée par Google)
pub fn is_target(lang: &str) -> bool {
    let t = target();
    let l = lang.to_ascii_lowercase();
    match t {
        // chinois traditionnel → simplifié : la traduction reste utile
        "zh-CN" => l == "zh-cn" || l == "zh",
        _ => l.starts_with(t),
    }
}

/// Premier service de Google, langue détectée automatiquement, plusieurs textes séparés par des retours à la ligne.
pub fn url_auto(text: &str) -> String {
    format!("https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={}&dt=t&q={}", target(), enc(text))
}

/// Second service de Google, un résultat par texte.
pub fn url_auto_multi(texts: &[&str]) -> String {
    let mut u = format!("https://clients5.google.com/translate_a/t?client=dict-chrome-ex&sl=auto&tl={}", target());
    for t in texts {
        u.push_str("&q=");
        u.push_str(&enc(t));
    }
    u
}

/// Réponse du premier service : texte traduit et langue détectée.
pub fn parse_auto(body: &str) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let parts = v.get(0)?.as_array()?;
    let s: String = parts.iter().filter_map(|p| p.get(0).and_then(|x| x.as_str())).collect();
    let lang = v.get(2).and_then(|x| x.as_str()).unwrap_or("").to_string();
    (!s.is_empty()).then_some((s, lang))
}

/// Réponse du second service : [["traduction","en"], …] (ou ["traduction", …]).
pub fn parse_auto_multi(body: &str, n: usize) -> Option<Vec<(String, String)>> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let arr = v.as_array()?;
    let out: Vec<(String, String)> = arr
        .iter()
        .filter_map(|x| {
            if let Some(s) = x.as_str() {
                Some((s.to_string(), String::new()))
            } else {
                let s = x.get(0)?.as_str()?.to_string();
                let l = x.get(1).and_then(|y| y.as_str()).unwrap_or("").to_string();
                Some((s, l))
            }
        })
        .collect();
    (out.len() == n).then_some(out)
}

/// Paquets de textes (adresse de taille raisonnable).
pub fn batches(texts: &[&str], max: usize) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    let mut len = 0usize;
    for (i, t) in texts.iter().enumerate() {
        let l = enc(t).len() + 8;
        if !cur.is_empty() && (len + l > max || cur.len() >= 60) {
            out.push(std::mem::take(&mut cur));
            len = 0;
        }
        cur.push(i);
        len += l;
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Finition française d'une traduction : réplique parlée (sous-titres) ou texte de page.
pub fn finish(src_lang: &str, src: &str, raw: &str, spoken: bool) -> String {
    // les finitions (tutoiement, oral, typographie) ne valent que pour le français
    if crate::scans::target() != crate::scans::Target::Fr {
        return raw.trim().to_string();
    }
    let code = src_lang.split('-').next().unwrap_or("");
    if spoken {
        if let Some(l) = Lang::from_code(code) {
            return scans::adapt(l, src, raw, "dialogue", None).fr;
        }
    }
    scans::typo(raw)
}

/// Texte qui ne demande pas de traduction (nombres, symboles, adresses).
pub fn skip(text: &str) -> bool {
    let t = text.trim();
    t.chars().filter(|c| c.is_alphabetic()).count() < 2 || t.starts_with("http://") || t.starts_with("https://") || t.len() > 5000
}

// ------------------------------------------------------------------ fichiers de sous-titres

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fmt {
    Vtt,
    Srt,
    Ass,
}

pub fn detect_fmt(text: &str) -> Option<Fmt> {
    let t = text.trim_start_matches('\u{feff}').trim_start();
    if t.starts_with("WEBVTT") {
        return Some(Fmt::Vtt);
    }
    if t.starts_with("[Script Info]") || t.contains("\n[Events]") || t.contains("\r\n[Events]") {
        return Some(Fmt::Ass);
    }
    if t.contains("-->") && t.lines().any(|l| l.contains("-->") && l.contains(',')) {
        return Some(Fmt::Srt);
    }
    if t.contains("-->") {
        return Some(Fmt::Vtt);
    }
    None
}

/// Un morceau de texte à traduire dans un fichier : où le remettre et comment.
#[derive(Debug, Clone)]
struct Slot {
    /// ligne (index) où commence le texte
    line: usize,
    /// nombre de lignes de texte (VTT/SRT) ; 1 pour ASS
    count: usize,
    /// préfixe gardé tel quel (balises de position, début de ligne ASS)
    prefix: String,
    /// italique sur toute la réplique
    italic: bool,
    /// texte à traduire (sans balises)
    text: String,
}

pub struct SubFile {
    fmt: Fmt,
    lines: Vec<String>,
    slots: Vec<Slot>,
    crlf: bool,
}

fn strip_tags_vtt(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in s.chars() {
        match c {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ")
}

fn esc_vtt(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Texte ASS : (balises de tête gardées, texte lisible, italique)
fn split_ass(text: &str) -> (String, String, bool) {
    let mut prefix = String::new();
    let mut rest = text;
    while rest.starts_with('{') {
        match rest.find('}') {
            Some(e) => {
                prefix.push_str(&rest[..=e]);
                rest = &rest[e + 1..];
            }
            None => break,
        }
    }
    let italic = prefix.contains("\\i1");
    // balises au milieu du texte retirées pour la traduction
    let mut clean = String::new();
    let mut depth = 0;
    for c in rest.chars() {
        match c {
            '{' => depth += 1,
            '}' if depth > 0 => depth -= 1,
            _ if depth == 0 => clean.push(c),
            _ => {}
        }
    }
    let clean = clean.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ");
    (prefix, clean, italic)
}

impl SubFile {
    pub fn parse(text: &str) -> Option<SubFile> {
        let fmt = detect_fmt(text)?;
        let crlf = text.contains("\r\n");
        let lines: Vec<String> = text.trim_start_matches('\u{feff}').split('\n').map(|l| l.trim_end_matches('\r').to_string()).collect();
        let mut slots = Vec::new();
        match fmt {
            Fmt::Vtt | Fmt::Srt => {
                let mut i = 0;
                while i < lines.len() {
                    if lines[i].contains("-->") {
                        let start = i + 1;
                        let mut j = start;
                        while j < lines.len() && !lines[j].trim().is_empty() {
                            j += 1;
                        }
                        if j > start {
                            let raw: Vec<&str> = lines[start..j].iter().map(|s| s.as_str()).collect();
                            let joined = raw.join("\n");
                            // position SRT ({\an8}) gardée devant
                            let (prefix, body) = if fmt == Fmt::Srt && joined.starts_with("{\\") {
                                match joined.find('}') {
                                    Some(e) => (joined[..=e].to_string(), joined[e + 1..].to_string()),
                                    None => (String::new(), joined.clone()),
                                }
                            } else {
                                (String::new(), joined.clone())
                            };
                            let b = body.trim();
                            let italic = (b.starts_with("<i>") && b.ends_with("</i>")) || (b.starts_with("{\\i1}"));
                            let text = strip_tags_vtt(&body.replace("{\\i1}", "").replace("{\\i0}", "")).trim().to_string();
                            if !skip(&text) {
                                slots.push(Slot { line: start, count: j - start, prefix, italic, text });
                            }
                        }
                        i = j;
                    } else {
                        i += 1;
                    }
                }
            }
            Fmt::Ass => {
                let mut fields = 10usize;
                let mut in_events = false;
                for (i, l) in lines.iter().enumerate() {
                    let t = l.trim();
                    if t.starts_with('[') {
                        in_events = t.eq_ignore_ascii_case("[Events]");
                        continue;
                    }
                    if !in_events {
                        continue;
                    }
                    if let Some(f) = t.strip_prefix("Format:") {
                        fields = f.split(',').count().max(2);
                        continue;
                    }
                    let Some(body) = l.strip_prefix("Dialogue:") else { continue };
                    // le texte est le dernier champ (il peut contenir des virgules)
                    let mut cut = 0usize;
                    let mut commas = 0;
                    for (k, c) in body.char_indices() {
                        if c == ',' {
                            commas += 1;
                            if commas == fields - 1 {
                                cut = k + 1;
                                break;
                            }
                        }
                    }
                    if commas < fields - 1 {
                        continue;
                    }
                    let text_field = &body[cut..];
                    if text_field.contains("\\p1") || text_field.contains("\\p2") {
                        continue; // dessin vectoriel, pas du texte
                    }
                    let (tags, clean, italic) = split_ass(text_field);
                    let clean = clean.trim().to_string();
                    if skip(&clean) {
                        continue;
                    }
                    slots.push(Slot { line: i, count: 1, prefix: format!("Dialogue:{}{}", &body[..cut], tags), italic, text: clean });
                }
            }
        }
        Some(SubFile { fmt, lines, slots, crlf })
    }

    pub fn fmt(&self) -> Fmt {
        self.fmt
    }

    /// Textes à traduire, dans l'ordre du fichier.
    pub fn texts(&self) -> Vec<String> {
        self.slots.iter().map(|s| s.text.clone()).collect()
    }

    /// Fichier remonté avec les traductions (None = réplique laissée telle quelle).
    pub fn rebuild(&self, fr: &[Option<String>]) -> String {
        let mut lines = self.lines.clone();
        let mut drop = vec![false; lines.len()];
        for (k, s) in self.slots.iter().enumerate() {
            let Some(Some(t)) = fr.get(k) else { continue };
            let t = t.trim();
            if t.is_empty() {
                continue;
            }
            match self.fmt {
                Fmt::Vtt | Fmt::Srt => {
                    let body: Vec<String> = t.split('\n').map(|x| if self.fmt == Fmt::Vtt { esc_vtt(x.trim()) } else { x.trim().to_string() }).collect();
                    let mut text = body.join("\n");
                    if s.italic {
                        text = format!("<i>{text}</i>");
                    }
                    lines[s.line] = format!("{}{}", s.prefix, text);
                    for d in 1..s.count {
                        drop[s.line + d] = true;
                    }
                }
                Fmt::Ass => {
                    let text = t.replace('\n', "\\N").replace('{', "(").replace('}', ")");
                    lines[s.line] = format!("{}{}", s.prefix, text);
                }
            }
        }
        let out: Vec<&str> = lines.iter().enumerate().filter(|(i, _)| !drop[*i]).map(|(_, l)| l.as_str()).collect();
        out.join(if self.crlf { "\r\n" } else { "\n" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vtt_aller_retour() {
        let f = "WEBVTT\n\nNOTE juste une note\n\n1\n00:00:01.000 --> 00:00:02.500 line:90%\n<i>Where are you going?</i>\n\n00:00:03.000 --> 00:00:04.000\nI'll be back\nsoon.\n\n00:00:05.000 --> 00:00:06.000\n♪♪\n";
        let s = SubFile::parse(f).unwrap();
        assert_eq!(s.fmt(), Fmt::Vtt);
        assert_eq!(s.texts(), vec!["Where are you going?".to_string(), "I'll be back\nsoon.".to_string()]);
        let out = s.rebuild(&[Some("Où vas-tu ?".into()), Some("Je reviens vite.".into())]);
        assert!(out.contains("00:00:01.000 --> 00:00:02.500 line:90%\n<i>Où vas-tu ?</i>\n"));
        assert!(out.contains("00:00:03.000 --> 00:00:04.000\nJe reviens vite.\n\n"));
        assert!(out.contains("♪♪"));
        assert!(out.starts_with("WEBVTT\n\nNOTE juste une note"));
    }

    #[test]
    fn srt_position() {
        let f = "1\r\n00:00:01,000 --> 00:00:02,000\r\n{\\an8}Hello there\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\nGood bye\r\n";
        let s = SubFile::parse(f).unwrap();
        assert_eq!(s.fmt(), Fmt::Srt);
        let out = s.rebuild(&[Some("Salut".into()), Some("Au revoir".into())]);
        assert!(out.contains("{\\an8}Salut\r\n"), "{out}");
        assert!(out.contains("Au revoir"));
    }

    #[test]
    fn ass_champs() {
        let f = "[Script Info]\nTitle: x\n\n[V4+ Styles]\nFormat: Name, Fontname\nStyle: Default,Arial\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\an8\\i1}Hello, my friend!\\NHow are you?\nDialogue: 0,0:00:03.00,0:00:04.00,Sign,,0,0,0,,{\\p1}m 0 0 l 10 10{\\p0}\nComment: 0,0:00:03.00,0:00:04.00,Default,,0,0,0,,note\n";
        let s = SubFile::parse(f).unwrap();
        assert_eq!(s.fmt(), Fmt::Ass);
        assert_eq!(s.texts(), vec!["Hello, my friend!\nHow are you?".to_string()]);
        let out = s.rebuild(&[Some("Salut, mon ami !\nComment vas-tu ?".into())]);
        assert!(out.contains("Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\an8\\i1}Salut, mon ami !\\NComment vas-tu ?"), "{out}");
        assert!(out.contains("{\\p1}m 0 0 l 10 10"));
    }

    #[test]
    fn reponses_google() {
        assert_eq!(parse_auto(r#"[[["Bonjour","Hello",null,null,1]],null,"en"]"#), Some(("Bonjour".into(), "en".into())));
        assert_eq!(parse_auto_multi(r#"[["Bonjour","en"],["Salut","en"]]"#, 2).unwrap()[1].0, "Salut");
        assert_eq!(parse_auto_multi(r#"["Bonjour"]"#, 1).unwrap()[0].0, "Bonjour");
        assert!(skip("12:30"));
        assert!(!skip("Hi"));
    }

    #[test]
    fn finition() {
        assert_eq!(finish("en", "WHERE ARE YOU GOING?", "Où vas-tu ?", true), "Où tu vas\u{202F}?");
        assert_eq!(finish("de", "Wohin?", "Où ?", true), "Où\u{202F}?");
    }
}
