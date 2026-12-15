//! Traduction de scans (manhwa coréen, manga japonais, manhua chinois, scans anglais).
//!
//! Chaîne complète : lignes lues dans l'image (OCR de Windows) → bulles dans l'ordre de lecture →
//! style de chaque bulle (couleurs, contour, épaisseur, forme de la bulle) → premier jet de
//! traduction (Google) → adaptation maison (glossaire, expressions courantes, tutoiement,
//! français oral des dialogues, typographie, mémoire de la série et corrections de l'utilisateur).
//! Rien ici ne dépend de Windows : tout est testé sur n'importe quel système.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

// ------------------------------------------------------------------ langues

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Lang {
    Ko,
    Ja,
    Zh,
    En,
}

// ------------------------------------------------------------------ langue d'arrivée

/// Langue vers laquelle les scans (et le texte des pages) sont traduits : celle de l'interface, ou une
/// autre choisie dans le panneau des scans (le turc, qui n'est pas une langue de l'interface).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Fr,
    En,
    Zh,
    Tr,
}

/// 0 : langue de l'interface ; sinon la langue choisie
static TARGET: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

impl Target {
    pub const CHOICES: [Target; 4] = [Target::Fr, Target::En, Target::Zh, Target::Tr];
    pub fn code(self) -> &'static str {
        match self {
            Target::Fr => "fr",
            Target::En => "en",
            Target::Zh => "zh",
            Target::Tr => "tr",
        }
    }
    /// Code de Google Traduction
    pub fn google(self) -> &'static str {
        match self {
            Target::Zh => "zh-CN",
            t => t.code(),
        }
    }
    /// Le traducteur du PC (modèles OPUS-MT) sait-il traduire vers cette langue ?
    pub fn offline(self) -> bool {
        self != Target::Tr
    }
    fn of_interface() -> Target {
        match crate::i18n::current() {
            crate::i18n::Lang::Fr => Target::Fr,
            crate::i18n::Lang::En => Target::En,
            crate::i18n::Lang::Zh => Target::Zh,
        }
    }
}

/// Langue d'arrivée en ce moment.
pub fn target() -> Target {
    match TARGET.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Target::Fr,
        2 => Target::En,
        3 => Target::Zh,
        4 => Target::Tr,
        _ => Target::of_interface(),
    }
}

/// Choix du réglage : "" (langue de l'interface), "fr", "en", "zh" ou "tr".
pub fn set_target(code: &str) {
    let v = Target::CHOICES.iter().position(|t| t.code() == code).map(|i| i as u8 + 1).unwrap_or(0);
    TARGET.store(v, std::sync::atomic::Ordering::Relaxed);
}

/// Réglage en cours : "" si la langue d'arrivée suit l'interface.
pub fn target_choice() -> &'static str {
    match TARGET.load(std::sync::atomic::Ordering::Relaxed) {
        0 => "",
        _ => target().code(),
    }
}

impl Lang {
    pub const ALL: [Lang; 4] = [Lang::Ko, Lang::Ja, Lang::Zh, Lang::En];
    /// Les scans sont-ils déjà dans la langue d'arrivée ? (anglais lu en anglais, chinois en chinois)
    pub fn same_as_target(self) -> bool {
        matches!((self, target()), (Lang::En, Target::En) | (Lang::Zh, Target::Zh))
    }
    /// Code pour la page et le traducteur
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ko => "ko",
            Lang::Ja => "ja",
            Lang::Zh => "zh",
            Lang::En => "en",
        }
    }
    pub fn from_code(s: &str) -> Option<Lang> {
        match s {
            "ko" => Some(Lang::Ko),
            "ja" => Some(Lang::Ja),
            "zh" | "zh-CN" | "zh-TW" => Some(Lang::Zh),
            "en" => Some(Lang::En),
            _ => None,
        }
    }
    /// Langue source pour Google (le chinois simplifié et traditionnel sont reconnus seuls)
    pub fn google(self) -> &'static str {
        match self {
            Lang::Zh => "auto",
            l => l.code(),
        }
    }
    /// Langues de reconnaissance de Windows à essayer, dans l'ordre
    pub fn ocr_tags(self) -> &'static [&'static str] {
        match self {
            Lang::Ko => &["ko"],
            Lang::Ja => &["ja"],
            Lang::Zh => &["zh-Hans", "zh-Hant"],
            Lang::En => &["en-US", "en-GB", "fr-FR"],
        }
    }
    /// Module de lecture à installer dans Windows (nom de la « capacité » Windows)
    pub fn ocr_capability(self) -> &'static str {
        match self {
            Lang::Ko => "Language.OCR~~~ko-KR~0.0.1.0",
            Lang::Ja => "Language.OCR~~~ja-JP~0.0.1.0",
            Lang::Zh => "Language.OCR~~~zh-CN~0.0.1.0",
            Lang::En => "Language.OCR~~~en-US~0.0.1.0",
        }
    }
    /// Mots séparés par des espaces ?
    pub fn spaced(self) -> bool {
        matches!(self, Lang::Ko | Lang::En)
    }
    pub fn name(self) -> &'static str {
        match self {
            Lang::Ko => "coréen",
            Lang::Ja => "japonais",
            Lang::Zh => "chinois",
            Lang::En => "anglais",
        }
    }
}

/// Parts d'écriture dans un texte : (hangeul, kana, idéogrammes, latin) sur le total des lettres.
pub fn scripts(s: &str) -> (f32, f32, f32, f32) {
    let (mut hg, mut kn, mut han, mut lat, mut n) = (0f32, 0f32, 0f32, 0f32, 0f32);
    for c in s.chars() {
        let u = c as u32;
        let k = match u {
            0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F => 0,
            0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => 1,
            0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF => 2,
            _ if c.is_ascii_alphabetic() || ('À'..='ÿ').contains(&c) => 3,
            _ => continue,
        };
        n += 1.0;
        match k {
            0 => hg += 1.0,
            1 => kn += 1.0,
            2 => han += 1.0,
            _ => lat += 1.0,
        }
    }
    if n == 0.0 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    (hg / n, kn / n, han / n, lat / n)
}

/// Langue d'un texte lu, si elle est nette.
pub fn detect(s: &str) -> Option<Lang> {
    let (hg, kn, han, lat) = scripts(s);
    if hg > 0.3 {
        Some(Lang::Ko)
    } else if kn > 0.08 {
        Some(Lang::Ja)
    } else if han > 0.4 {
        Some(Lang::Zh)
    } else if lat > 0.6 {
        Some(Lang::En)
    } else {
        None
    }
}

// ------------------------------------------------------------------ lignes et bulles

/// Ligne de texte lue par Windows, en pixels de l'image d'origine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Line {
    fn size(&self) -> f32 {
        let chars = self.text.chars().filter(|c| !c.is_whitespace()).count().max(1) as f32;
        if self.h > self.w * 1.5 {
            self.w // colonne verticale : la largeur donne la taille des caractères
        } else if chars <= 2.0 {
            self.w.min(self.h)
        } else {
            self.h
        }
    }
    fn vertical(&self) -> bool {
        self.h > self.w * 1.5 && self.text.chars().filter(|c| !c.is_whitespace()).count() >= 2
    }
}

/// Bulle (ou encadré) : texte dans l'ordre de lecture et position dans l'image.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Block {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub text: String,
    pub vertical: bool,
    /// taille des caractères (pixels)
    pub size: f32,
}

fn gap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    (a0.max(b0) - a1.min(b1)).max(0.0)
}
fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    (a1.min(b1) - a0.max(b0)).max(0.0)
}

fn find(p: &mut [usize], i: usize) -> usize {
    let mut r = i;
    while p[r] != r {
        r = p[r];
    }
    let mut i = i;
    while p[i] != r {
        let n = p[i];
        p[i] = r;
        i = n;
    }
    r
}

/// Regroupe les lignes en bulles et les range dans l'ordre de lecture
/// (de haut en bas ; de droite à gauche pour le japonais, de gauche à droite sinon).
pub fn group(lines: &[Line], lang: Lang) -> Vec<Block> {
    let lines: Vec<&Line> = lines.iter().filter(|l| !l.text.trim().is_empty() && l.w > 0.0 && l.h > 0.0).collect();
    let n = lines.len();
    let mut parent: Vec<usize> = (0..n).collect();
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (lines[i], lines[j]);
            let (sa, sb) = (a.size(), b.size());
            if sa / sb > 2.2 || sb / sa > 2.2 {
                continue; // tailles trop différentes : pas la même bulle
            }
            let s = (sa + sb) / 2.0;
            let gx = gap(a.x, a.x + a.w, b.x, b.x + b.w);
            let gy = gap(a.y, a.y + a.h, b.y, b.y + b.h);
            let ox = overlap(a.x, a.x + a.w, b.x, b.x + b.w);
            let oy = overlap(a.y, a.y + a.h, b.y, b.y + b.h);
            let near = (gy <= 0.9 * s && ox > 0.0) || (gx <= 0.9 * s && oy > 0.0) || (gx <= 0.4 * s && gy <= 0.4 * s);
            if near {
                let (ri, rj) = (find(&mut parent, i), find(&mut parent, j));
                parent[ri] = rj;
            }
        }
    }
    let mut groups: HashMap<usize, Vec<&Line>> = HashMap::new();
    for i in 0..n {
        let r = find(&mut parent, i);
        groups.entry(r).or_default().push(lines[i]);
    }
    let mut blocks: Vec<Block> = groups.into_values().filter_map(|g| make_block(g, lang)).collect();
    order(&mut blocks, lang);
    blocks
}

fn make_block(mut g: Vec<&Line>, lang: Lang) -> Option<Block> {
    let x0 = g.iter().map(|l| l.x).fold(f32::MAX, f32::min);
    let y0 = g.iter().map(|l| l.y).fold(f32::MAX, f32::min);
    let x1 = g.iter().map(|l| l.x + l.w).fold(f32::MIN, f32::max);
    let y1 = g.iter().map(|l| l.y + l.h).fold(f32::MIN, f32::max);
    let mut sizes: Vec<f32> = g.iter().map(|l| l.size()).collect();
    sizes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    // médiane basse : une ligne mal mesurée (boîte trop haute) ne grossit pas une bulle de deux lignes
    let size = sizes[(sizes.len() - 1) / 2];
    // Vertical : colonnes hautes, ou caractères isolés empilés dans une forme haute et étroite.
    let tall = g.iter().filter(|l| l.vertical()).count();
    let singles = g.iter().filter(|l| l.text.chars().filter(|c| !c.is_whitespace()).count() <= 2).count();
    let vertical = matches!(lang, Lang::Ja | Lang::Zh)
        && (tall * 2 > g.len() || (g.len() >= 3 && singles * 10 >= g.len() * 8 && (y1 - y0) > (x1 - x0) * 1.3));
    let sep = if lang.spaced() { " " } else { "" };
    let text = if vertical {
        // colonnes de droite à gauche, chacune de haut en bas
        let mut cols: Vec<(f32, Vec<&Line>)> = Vec::new();
        for l in g {
            let cx = l.x + l.w / 2.0;
            match cols.iter_mut().find(|(c, _)| (c - cx).abs() < size * 0.6) {
                Some((_, v)) => v.push(l),
                None => cols.push((cx, vec![l])),
            }
        }
        cols.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        cols.into_iter()
            .map(|(_, mut v)| {
                v.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal));
                v.iter().map(|l| l.text.trim()).collect::<Vec<_>>().join("")
            })
            .collect::<Vec<_>>()
            .join(sep)
    } else {
        // lignes de haut en bas ; sur une même ligne, de gauche à droite
        g.sort_by(|a, b| {
            let (ca, cb) = (a.y + a.h / 2.0, b.y + b.h / 2.0);
            if (ca - cb).abs() < size * 0.5 {
                a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal)
            } else {
                ca.partial_cmp(&cb).unwrap_or(std::cmp::Ordering::Equal)
            }
        });
        g.iter().map(|l| l.text.trim()).collect::<Vec<_>>().join(sep)
    };
    let text = clean_text(&text, lang);
    if !keep(&text, lang) {
        return None;
    }
    Some(Block { x: x0, y: y0, w: x1 - x0, h: y1 - y0, text, vertical, size })
}

/// Erreurs de lecture fréquentes dans les polices de BD anglaises (en capitales) :
/// U lu comme V (« BVT », « YOV »), O lu comme 0 au milieu d'un mot.
/// Mots anglais les plus fréquents, rangés par fréquence (rang 0 = le plus courant).
fn en_words() -> &'static HashMap<&'static str, u32> {
    static W: std::sync::OnceLock<HashMap<&'static str, u32>> = std::sync::OnceLock::new();
    W.get_or_init(|| include_str!("../assets/en-mots.txt").lines().enumerate().map(|(i, w)| (w, i as u32)).collect())
}

/// Lettres que Windows confond dans les polices de bande dessinée : D lu P, G lu &, U lu LI…
/// Relevé sur les pages gardées pour l'étude : G lu pour B ou E (« GUILT », « CAMG »), M pour H (« SMUT UP »),
/// K, A ou G pour H (« ENOUGK », « ANOTAER », « WGO »), V pour Y (« MV »), T pour I (« TS »), C pour E (« BECOMC »),
/// C pour G (« COINC » → GOING), U pour H (« UUNTERS » → HUNTERS, « TUE » → THE).
const OCR_SWAPS: &[(&str, &str)] = &[
    ("p", "d"), ("&", "g"), ("li", "u"), ("3", "b"), ("0", "o"), ("1", "i"), ("1", "l"), ("5", "s"), ("6", "g"),
    ("8", "b"), ("7", "t"), ("|", "i"), ("$", "s"), ("rn", "m"), ("cl", "d"),
    ("g", "b"), ("g", "e"), ("g", "h"), ("m", "h"), ("k", "h"), ("a", "h"), ("v", "y"), ("t", "i"), ("c", "e"),
    ("c", "g"), ("u", "h"),
];

/// Mot (en minuscules) mal lu : la version corrigée si elle est un mot anglais nettement plus courant
/// (« anp » → and, « waitin& » → waiting, « pipn't » → didn't ; « heap » reste heap).
pub fn dict_fix(low: &str) -> Option<String> {
    let words = en_words();
    let own = words.get(low).copied();
    if own.map(|r| r < 2000).unwrap_or(false) {
        return None;
    }
    let mut opts: Vec<(usize, usize, &str)> = Vec::new();
    for (from, to) in OCR_SWAPS {
        let mut start = 0;
        while let Some(p) = low[start..].find(from) {
            opts.push((start + p, from.len(), to));
            start += p + from.len();
        }
    }
    if opts.is_empty() || opts.len() > 10 {
        return None;
    }
    let mut best: Option<(u32, u32, String)> = None;
    for mask in 1u32..(1 << opts.len()) {
        // pas plus d'une lettre changée sur deux (« UGRC » n'est pas HERE)
        if mask.count_ones() as usize * 2 > low.chars().count() {
            continue;
        }
        let mut chosen: Vec<&(usize, usize, &str)> = opts.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, o)| o).collect();
        chosen.sort_by_key(|o| o.0);
        if chosen.windows(2).any(|w| w[0].0 + w[0].1 > w[1].0) {
            continue;
        }
        let mut cand = String::with_capacity(low.len() + 2);
        let mut at = 0;
        for o in &chosen {
            cand.push_str(&low[at..o.0]);
            cand.push_str(o.2);
            at = o.0 + o.1;
        }
        cand.push_str(&low[at..]);
        // le moins de lettres changées d'abord (« MG » → ME plutôt que HE), puis le mot le plus courant ;
        // les mots rares (sigles, abréviations : « HRH », « WYO ») ne servent pas de correction
        if let Some(&r) = words.get(cand.as_str()).filter(|r| **r < 20_000 || cand.len() >= 6) {
            let n = mask.count_ones();
            if best.as_ref().map(|b| (n, r) < (b.1, b.0)).unwrap_or(true) {
                best = Some((r, n, cand));
            }
        }
    }
    let (r, _, cand) = best?;
    match own {
        Some(o) if (o as u64) < (r as u64 + 1) * 64 => None,
        _ => Some(cand),
    }
}

pub fn fix_ocr_en(s: &str) -> String {
    const WITH_U: &[&str] = &[
        "but", "you", "your", "yours", "up", "us", "out", "about", "just", "would", "could", "should", "through", "because", "turn",
        "must", "under", "until", "much", "such", "run", "fun", "gun", "sun", "hurt", "hurry", "true", "truth", "trust", "rule",
        "use", "used", "useless", "sure", "pure", "cut", "shut", "put", "push", "pull", "full", "fully", "luck", "lucky", "stuck",
        "enough", "though", "thought", "brought", "fought", "found", "around", "sound", "ground", "round", "house", "mouth",
        "south", "youth", "young", "huh", "uh", "ugh", "hmph", "hum", "humph", "unless", "ultimate", "unit", "upon", "usual",
        "usually", "build", "built", "guild", "guard", "guess", "guy", "guys", "human", "humans", "hunter", "hunters", "hundred",
        "number", "pursue", "result", "future", "nature", "culture", "court", "four", "hour", "hours", "our", "ours", "four",
        "suddenly", "sudden", "super", "surprise", "subject", "success", "successful", "student", "study", "stupid", "summon",
        "summoned", "shout", "doubt", "count", "country", "trouble", "double", "touch", "tough", "rough", "enough", "punch",
        "bug", "hug", "drug", "mud", "blood", "bloody", "sword", "duke", "duchess", "emperor", "queue", "tongue", "argue",
        "continue", "value", "issue", "rescue", "pursuit", "thus", "plus", "minus", "bonus", "status", "focus", "virus",
        "mana", "hurts", "quick", "quickly", "quiet", "quite", "quit", "question", "quest", "queen", "equal", "unique",
    ];
    const WITH_V: &[&str] = &[
        "very", "over", "have", "give", "gave", "given", "never", "even", "ever", "every", "live", "lived", "love", "loved", "move",
        "save", "saved", "voice", "view", "value", "five", "seven", "wave", "vow", "vote", "visit", "level", "evil", "devil",
        "heaven", "heavy", "seven", "eleven", "brave", "grave", "leave", "believe", "receive", "survive", "survived", "alive",
        "arrive", "arrived", "drive", "dive", "above", "victory", "village", "vast", "void", "vein", "veins", "vice", "vile",
    ];
    let mut out = Vec::new();
    for w in s.split(' ') {
        let letters: String = w.chars().filter(|c| c.is_alphabetic()).collect();
        let mut nw = w.to_string();
        // une seule lettre au milieu de chiffres (« 800K ») : corrigé seulement si ça donne un vrai mot
        if letters.len() == 1 && letters.chars().all(|c| c.is_uppercase()) && w.chars().filter(|c| c.is_ascii_digit()).count() >= 2 {
            let core: String = w.chars().filter(|c| c.is_alphanumeric()).collect();
            let mapped: String = core.chars().map(|c| match c { '0' => 'o', '1' => 'i', '5' => 's', '6' => 'g', '8' => 'b', c => c.to_ascii_lowercase() }).collect();
            if mapped.chars().all(|c| c.is_ascii_alphabetic()) && mapped.len() >= 3 && en_words().get(mapped.as_str()).map(|r| *r < 20_000).unwrap_or(false) {
                nw = w.replacen(core.as_str(), &mapped.to_uppercase(), 1);
            }
        }
        if letters.len() >= 2 && letters.chars().all(|c| c.is_uppercase()) {
            // chiffres lus à la place de lettres (« G0LD », « VSIN6 »), sauf les ordinaux (« 1ST », « 3RD »)
            let core: String = nw.chars().filter(|c| c.is_alphanumeric()).collect();
            let ordinal = core.trim_start_matches(|c: char| c.is_ascii_digit()).len() <= 2 && core.starts_with(|c: char| c.is_ascii_digit());
            if nw.chars().any(|c| c.is_ascii_digit()) && !ordinal {
                nw = nw.chars().map(|c| match c { '0' => 'O', '1' => 'I', '5' => 'S', '6' => 'G', '8' => 'B', _ => c }).collect();
            }
            let letters: String = nw.chars().filter(|c| c.is_alphabetic()).collect();
            let low = letters.to_lowercase();
            if low.contains('v') && !WITH_V.contains(&low.as_str()) {
                let cand = low.replace('v', "u");
                // en anglais, un V est presque toujours suivi d'une voyelle : « BVT », « OVT », « VSING » sont des U
                let lone = low.char_indices().any(|(i, c)| c == 'v' && low[i + 1..].chars().next().map(|n| !"aeiouyv".contains(n)).unwrap_or(false));
                if WITH_U.contains(&cand.as_str()) || lone {
                    nw = nw.replace('V', "U");
                }
            }
            // lettres mal lues, corrigées au dictionnaire : « ANP » → AND, « WAITIN& » → WAITING
            let keep = |c: char| c.is_alphanumeric() || matches!(c, '&' | '|' | '$' | '\'');
            let start = nw.find(|c: char| keep(c) && c != '\'').unwrap_or(nw.len());
            let end = nw.rfind(|c: char| keep(c) && c != '\'').map(|i| i + nw[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)).unwrap_or(start);
            if end > start {
                let core = &nw[start..end];
                if !ordinal && core.chars().all(keep) && core.chars().any(|c| c.is_alphabetic()) {
                    if let Some(fixed) = dict_fix(&core.to_lowercase()) {
                        nw = format!("{}{}{}", &nw[..start], fixed.to_uppercase(), &nw[end..]);
                    }
                }
            }
        }
        out.push(nw);
    }
    // « AS MUCH AS 1 TRUSTED » : un 1 isolé entre deux mots est un I
    const AFTER_I: &[&str] = &["AM", "WILL", "CAN", "WAS", "HAVE", "HAD", "DON'T", "DIDN'T", "CAN'T", "WON'T", "DID", "KNOW", "THINK", "WANT", "MUST",
        "SHOULD", "COULD", "WOULD", "NEED", "SEE", "SAW", "SAID", "JUST", "ALSO", "NEVER", "ALWAYS", "REALLY", "FEEL", "FELT", "THOUGHT", "GUESS", "MEAN", "LOVE", "HATE"];
    for i in 0..out.len() {
        // « T SENSE NO MANA » : un T isolé lu à la place du pronom I (même règle que pour le 1)
        if out[i] == "1" || (out[i] == "T" && out.len() > 1) {
            let next = out.get(i + 1).map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'')).unwrap_or("");
            let prev_word = i == 0 || out[i - 1].chars().any(|c| c.is_alphabetic()) || out[i - 1].ends_with([',', '.', '!', '?', '…']);
            const UNITS: &[&str] = &["HOUR", "DAY", "WEEK", "MONTH", "YEAR", "MINUTE", "SECOND", "TIME", "MORE", "OF", "ON", "OR", "AND", "PERSON", "MAN", "WOMAN", "STEP", "SHOT", "HIT", "MOVE"];
            let word = next.len() >= 2 && next.chars().all(|c| c.is_ascii_uppercase() || c == '\'');
            if prev_word && (AFTER_I.contains(&next) || (next.len() > 3 && next.ends_with("ED")) || (word && !UNITS.contains(&next) && !next.ends_with('S'))) {
                out[i] = "I".to_string();
            }
        }
    }
    // « HMM 2 » : le point d'interrogation final lu comme un 2
    if out.len() >= 2 && out.last().map(|w| w == "2").unwrap_or(false) && out[out.len() - 2].chars().all(|c| c.is_alphabetic()) {
        out.pop();
        if let Some(l) = out.last_mut() {
            l.push('?');
        }
    }
    context_fix(&mut out);
    dash_fix(&mut out);
    question_fix(&mut out);
    tilde_fix(&mut out);
    out.join(" ")
}

/// Cœur d'un mot (sans la ponctuation autour) en minuscules.
fn word_core(t: &str) -> String {
    t.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').trim_matches('\'').to_lowercase()
}

fn ends_sentence(t: &str) -> bool {
    t.trim_end_matches(['"', '\'', '”', ')']).ends_with(['.', '!', '?', ';', ':', '…'])
}

/// Tiret long lu comme un trait d'union : « NOT JUST US-THEY'VE BROKEN THROUGH » → US—THEY'VE.
/// Seulement devant un début de phrase (pronom, forme contractée) : « WELL-KNOWN », « X-RAY » ne bougent pas,
/// pas plus que les bégaiements (« T-THAT ») ni les répétitions (« SO-SO »).
fn dash_fix(out: &mut [String]) {
    const STARTS: &[&str] = &[
        "i", "you", "he", "she", "it", "we", "they", "there", "that", "this", "what", "why", "how", "who", "but", "and", "so", "or", "if",
        "wait", "no", "yes", "hey", "damn", "then", "because",
    ];
    for t in out.iter_mut() {
        let Some(p) = t.find('-') else { continue };
        let (a, b) = (&t[..p], &t[p + 1..]);
        let (ca, cb) = (word_core(a), word_core(b));
        let letters = |s: &str| s.len() >= 2 && s.chars().all(|c| c.is_ascii_alphabetic() || c == '\'');
        if !letters(&ca) || cb.is_empty() || !cb.chars().all(|c| c.is_ascii_alphabetic() || c == '\'') || ca == cb || cb.starts_with(ca.as_str()) {
            continue;
        }
        if !a.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase()) || a.ends_with(|c: char| !c.is_alphanumeric()) {
            continue;
        }
        // « HUI-I? » : la phrase s'arrête juste après, ce n'est pas une incise
        if (cb.contains('\'') || STARTS.contains(&cb.as_str())) && !ends_sentence(b) {
            *t = format!("{a}—{b}");
        }
    }
}

/// Mot interrogatif mal lu en tête de phrase : « WAY HAVEN'T THEY COME YET?! » → WHY (A lu pour H).
/// « WAY » devant un auxiliaire en début de phrase n'existe pas en anglais.
fn question_fix(out: &mut [String]) {
    const AUX: &[&str] = &[
        "haven't", "hasn't", "don't", "doesn't", "didn't", "can't", "won't", "isn't", "aren't", "wasn't", "weren't", "wouldn't", "shouldn't",
        "couldn't", "do", "does", "did", "is", "are", "was", "were", "would", "should", "could", "can", "will", "have", "has", "am",
    ];
    for i in 0..out.len() {
        if word_core(&out[i]) != "way" || out[i].chars().any(|c| c.is_lowercase()) || (i > 0 && !ends_sentence(&out[i - 1])) || ends_sentence(&out[i]) {
            continue;
        }
        if out.get(i + 1).map(|n| AUX.contains(&word_core(n).as_str())).unwrap_or(false) {
            out[i] = out[i].replacen("WAY", "WHY", 1);
        }
    }
}

/// Vague finale (« EXCUSE ME~ ») lue comme un N : « EXCUSE MEN ». Seulement à la fin de la bulle, sans
/// ponctuation après, quand le mot sans son N va beaucoup mieux avec le précédent.
fn tilde_fix(out: &mut [String]) {
    let n = out.len();
    if n < 2 {
        return;
    }
    let last = out[n - 1].clone();
    if !last.ends_with('N') || !last.chars().all(|c| c.is_ascii_uppercase() || c == '\'') || last.len() < 3 {
        return;
    }
    let prev = &out[n - 2];
    if ends_sentence(prev) || prev.ends_with(',') {
        return;
    }
    let (p, w) = (word_core(prev), last[..last.len() - 1].to_lowercase());
    if en_words().get(w.as_str()).map(|r| *r >= 20_000).unwrap_or(true) {
        return;
    }
    let (good, bad) = (pair_count(&p, &w), pair_count(&p, &last.to_lowercase()));
    if good >= 20 && good >= (bad + 1) * 10 {
        out[n - 1] = format!("{}~", &last[..last.len() - 1]);
    }
}

// ------------------------------------------------------------------ bégaiements, vague finale

/// Ce qui entoure une réplique sans être à traduire : un bégaiement en tête (« WH-WHAT », « WA... WHO »)
/// et une vague finale (« EXCUSE ME~ »). Retirés avant la traduction, remis sur le français.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Decor {
    /// séparateur du bégaiement de tête : « - » ou « ... »
    pub stutter: Option<&'static str>,
    pub tilde: bool,
}

fn stutter_of(a: &str, b: &str, dots: bool) -> bool {
    let (la, lb) = (a.to_lowercase(), b.to_lowercase());
    let lb = lb.trim_end_matches(|c: char| !c.is_alphabetic());
    if la.is_empty() || la.chars().count() > 3 || lb.chars().count() <= la.chars().count() || !la.chars().all(|c| c.is_alphabetic()) {
        return false;
    }
    // « NO... NOTHING » n'est pas un bégaiement : après un vrai mot, la suite reste courte (« IT... IT'S », « SO... SORRY »)
    if dots && lb.chars().count() > la.chars().count() + 3 && en_words().get(la.as_str()).map(|r| *r < 5_000).unwrap_or(false) {
        return false;
    }
    if lb.starts_with(la.as_str()) {
        return true;
    }
    // « WA... WHO » : la deuxième lettre mal lue, la première est la bonne
    dots && la.chars().count() == 2 && la.chars().next() == lb.chars().next()
}

/// Retire le bégaiement de tête (et ceux d'un mot au milieu, « LIKE T-THAT » → LIKE THAT) et la vague finale.
pub fn undecorate(s: &str) -> (String, Decor) {
    static RX: OnceLock<(Regex, Regex)> = OnceLock::new();
    let (head, mid) = RX.get_or_init(|| {
        (
            Regex::new(r"^\s*(\p{L}{1,3})(-|\s?(?:\.{2,3}|…)\s?)(\p{L}[\p{L}'’]*)").unwrap(),
            Regex::new(r"\b(\p{L}{1,2})-(\p{L}[\p{L}'’]*)").unwrap(),
        )
    });
    let mut d = Decor::default();
    let mut t = s.trim().to_string();
    if let Some(c) = head.captures(&t) {
        let (a, sep, b) = (&c[1], &c[2], &c[3]);
        let dots = sep != "-";
        if stutter_of(a, b, dots) {
            d.stutter = Some(if dots { "... " } else { "-" });
            let start = c.get(3).map(|m| m.start()).unwrap_or(0);
            t = capitalize(&t[start..]);
        }
    }
    t = mid
        .replace_all(&t, |c: &regex::Captures| if stutter_of(&c[1], &c[2], false) { c[2].to_string() } else { c[0].to_string() })
        .into_owned();
    let trimmed = t.trim_end_matches(['~', '〜', '～']);
    if trimmed.len() < t.len() && trimmed.chars().any(|c| c.is_alphabetic()) {
        d.tilde = true;
        t = trimmed.trim_end().to_string();
    }
    (t, d)
}

/// Remet sur la traduction ce que `undecorate` a retiré : « Qui êtes-vous ? » → « Q... Qui êtes-vous ? »,
/// « Excusez-moi. » → « Excusez-moi~ ».
pub fn redecorate(tr: &str, d: &Decor) -> String {
    let mut t = tr.trim().to_string();
    if t.is_empty() {
        return t;
    }
    if let Some(sep) = d.stutter {
        if let Some((i, c)) = t.char_indices().find(|(_, c)| c.is_alphabetic()) {
            let first: String = c.to_uppercase().collect();
            let rest = if sep == "-" { c.to_lowercase().collect::<String>() } else { c.to_string() };
            t = format!("{}{first}{sep}{rest}{}", &t[..i], &t[i + c.len_utf8()..]);
        }
    }
    if d.tilde {
        let base = t.trim_end_matches(['.', '。']).trim_end();
        t = format!("{base}~");
    }
    t
}

// ------------------------------------------------------------------ correction avec les mots voisins

/// Nombre d'occurrences d'une paire de mots anglais (« shut up », « go back »), relevé dans une
/// quarantaine de romans du domaine public (Projet Gutenberg). Table triée : rang du premier mot,
/// rang du second (dans en-mots.txt), nombre ; 6 octets par paire.
pub fn pair_count(a: &str, b: &str) -> u32 {
    static P: &[u8] = include_bytes!("../assets/en-paires.bin");
    let w = en_words();
    let (Some(&ra), Some(&rb)) = (w.get(a), w.get(b)) else { return 0 };
    if ra > 0xffff || rb > 0xffff {
        return 0;
    }
    let key = (ra << 16) | rb;
    let rec = |i: usize| {
        let o = i * 6;
        let k = ((u16::from_le_bytes([P[o], P[o + 1]]) as u32) << 16) | u16::from_le_bytes([P[o + 2], P[o + 3]]) as u32;
        (k, u16::from_le_bytes([P[o + 4], P[o + 5]]) as u32)
    };
    let (mut lo, mut hi) = (0usize, P.len() / 6);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let (k, n) = rec(mid);
        if k == key {
            return n;
        }
        if k < key {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    0
}

/// Mots proches d'une lecture douteuse : une ou deux lettres confondues (table OCR_SWAPS), chiffres
/// lus à la place de lettres (« 60 » → go), une dernière lettre oubliée (« MUS » → must).
/// (Pas de lettre retirée : « MANA » deviendrait MAN.)
fn near_words(low: &str) -> Vec<String> {
    let known = en_words().get(low).map(|r| *r < 20_000).unwrap_or(false);
    let words = en_words();
    let mut out: Vec<String> = Vec::new();
    let mut push = |c: String| {
        if c != low && c.len() >= 2 && words.get(c.as_str()).map(|r| *r < 15_000).unwrap_or(false) && !out.contains(&c) {
            out.push(c);
        }
    };
    if low.chars().all(|c| c.is_ascii_digit()) {
        let m: String = low.chars().map(|c| match c { '0' => 'o', '1' => 'i', '5' => 's', '6' => 'g', '8' => 'b', '7' => 't', '3' => 'b', c => c }).collect();
        push(m);
        return out;
    }
    let one = |w: &str| -> Vec<String> {
        let mut v = Vec::new();
        for (from, to) in OCR_SWAPS {
            let mut start = 0;
            while let Some(p) = w[start..].find(from) {
                let at = start + p;
                v.push(format!("{}{}{}", &w[..at], to, &w[at + from.len()..]));
                start = at + from.len();
            }
        }
        v
    };
    for c in one(low) {
        for c2 in one(&c) {
            push(c2);
        }
        push(c);
    }
    // lettre oubliée à la fin : seulement pour un mot qui n'existe pas (« FACE » ne devient pas FACED)
    if !known && low.len() >= 3 && low.chars().all(|c| c.is_ascii_alphabetic()) {
        for l in "tsdehyrnlkg".chars() {
            push(format!("{low}{l}"));
        }
    }
    out
}

/// Deuxième passage, avec les mots voisins : un mot qui ne va avec aucun de ses voisins est remplacé
/// par un mot proche qui va avec eux (« I GUILT UP » → BUILT UP, « SMUT UP » → SHUT UP,
/// « CAN 60 BACK » → GO BACK). Les mots coupés en deux sont recollés (« TROUBLESO ME » → TROUBLESOME).
/// Seulement en capitales (texte de bande dessinée) ; les noms (romanisation coréenne) restent tels quels.
fn context_fix(out: &mut Vec<String>) {
    let words = en_words();
    let rank = |w: &str| words.get(w).copied().unwrap_or(u32::MAX);
    let core = |t: &str| -> (usize, usize) {
        let keep = |c: char| c.is_alphanumeric() || c == '\'';
        let s = t.find(|c: char| keep(c) && c != '\'').unwrap_or(t.len());
        let e = t.rfind(|c: char| keep(c) && c != '\'').map(|i| i + t[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)).unwrap_or(s);
        (s, e.max(s))
    };
    let caps = |t: &str| t.chars().any(|c| c.is_alphanumeric()) && t.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase());
    // mots coupés en deux par la lecture
    let mut i = 0;
    while i + 1 < out.len() {
        let (a, b) = (&out[i], &out[i + 1]);
        let (sa, ea) = core(a);
        let (sb, eb) = core(b);
        let ok = caps(a) && caps(b) && ea == a.len() && sb == 0 && ea > sa && eb > sb;
        if ok {
            let (la, lb) = (a[sa..ea].to_lowercase(), b[sb..eb].to_lowercase());
            let joined = format!("{la}{lb}");
            if joined.len() >= 6 && la.chars().all(|c| c.is_ascii_alphabetic()) && lb.chars().all(|c| c.is_ascii_alphabetic()) && rank(&joined) < 30_000 && (rank(&la) >= 20_000 || rank(&lb) >= 20_000) {
                let merged = format!("{}{}", a, b);
                out[i] = merged;
                out.remove(i + 1);
                continue;
            }
        }
        i += 1;
    }
    let ends = |t: &str| t.trim_end_matches(['"', '\'', '”', ')']).ends_with(['.', '!', '?', ';', ':', '…']);
    for i in 0..out.len() {
        let t = out[i].clone();
        if !caps(&t) {
            continue;
        }
        let (s, e) = core(&t);
        if e <= s {
            continue;
        }
        let low = t[s..e].to_lowercase();
        if low.len() < 2 || rank(&low) < 300 || looks_romanized(&low) || low.contains('\'') {
            continue;
        }
        let word_of = |j: usize| -> Option<String> {
            let w = out.get(j)?;
            let (s, e) = core(w);
            let c = w[s..e].to_lowercase();
            (c.chars().any(|ch| ch.is_alphabetic()) && caps(w)).then_some(c)
        };
        let prev = if i > 0 && !ends(&out[i - 1]) { word_of(i - 1) } else { None };
        let next = if !ends(&t) { word_of(i + 1) } else { None };
        if prev.is_none() && next.is_none() {
            continue;
        }
        let support = |w: &str| prev.as_deref().map(|p| pair_count(p, w)).unwrap_or(0) + next.as_deref().map(|n| pair_count(w, n)).unwrap_or(0);
        // un mot courant bien lu ne bouge pas, même sans voisin connu (« HOW DID THAT HAPPEN »)
        if rank(&low) < 5_000 || (rank(&low) < 20_000 && support(&low) > 0) {
            continue;
        }
        let digits = low.chars().all(|c| c.is_ascii_digit());
        // un vrai mot (« PROP IT UP ») n'est remplacé que si les voisins le contredisent nettement
        let needed = if rank(&low) < 20_000 { 20 } else { 5 };
        let mut best: Option<(u32, String)> = None;
        for c in near_words(&low) {
            let both = prev.as_deref().map(|p| pair_count(p, &c)).unwrap_or(0) > 0 && next.as_deref().map(|n| pair_count(&c, n)).unwrap_or(0) > 0;
            if digits && !both {
                continue; // un nombre n'est changé en mot que si les deux voisins le confirment
            }
            let sc = support(&c);
            if sc >= needed && best.as_ref().map(|b| sc > b.0).unwrap_or(true) {
                best = Some((sc, c));
            }
        }
        if let Some((_, c)) = best {
            out[i] = format!("{}{}{}", &t[..s], c.to_uppercase(), &t[e..]);
        }
    }
}

/// Note d'une lecture (pour choisir entre deux lectures du même texte) : les mots propres comptent,
/// les mélanges de chiffres et de lettres, les casses mélangées et les symboles parasites pénalisent.
pub fn ocr_quality(lang: Lang, text: &str) -> f32 {
    if lang != Lang::En {
        let (hg, kn, han, _) = scripts(text);
        let n = text.chars().filter(|c| !c.is_whitespace()).count() as f32;
        let good = match lang {
            Lang::Ko => hg,
            Lang::Ja => kn + han,
            _ => han,
        };
        // lettres coréennes isolées (« ㅎ ») et barres (« | ») : des traits du dessin lus comme du texte ;
        // la ponctuation ne compte pas (une lecture bruitée en ajoute beaucoup)
        let stray = text.chars().filter(|c| ('\u{3131}'..='\u{318E}').contains(c) || *c == '|').count() as f32;
        let letters = text.chars().filter(|c| c.is_alphanumeric()).count() as f32;
        let n = if lang == Lang::Ko { letters } else { n };
        return n * good - n * (1.0 - good) * 1.5 - stray * 4.0;
    }
    let mut score = 0.0;
    for w in text.split_whitespace() {
        let core = w.trim_matches(|c: char| !c.is_alphanumeric());
        if core.is_empty() {
            continue;
        }
        let letters = core.chars().filter(|c| c.is_alphabetic()).count();
        let digits = core.chars().filter(|c| c.is_ascii_digit()).count();
        let other = core.chars().count() - letters - digits - core.chars().filter(|c| "'’-".contains(*c)).count();
        let upper = core.chars().filter(|c| c.is_uppercase()).count();
        let lower = core.chars().filter(|c| c.is_lowercase()).count();
        if letters > 0 && digits > 0 || other > 0 {
            score -= 2.0;
        } else if upper > 1 && lower > 0 && !(upper == 1 && core.starts_with(|c: char| c.is_uppercase())) {
            score -= 1.0;
        } else if letters > 0 {
            // mot sans voyelle (hors sigles courts) : lecture douteuse
            let vowels = core.chars().filter(|c| "aeiouyAEIOUY".contains(*c)).count();
            score += if vowels == 0 && letters > 3 { -0.5 } else { 1.0 };
        }
    }
    score
}

/// Bloc à ignorer : bruit de lecture (« QQ », « ee4/Q ») ou onomatopée dessinée en grand (« Owns. »).
pub fn noise(lang: Lang, b: &Block, page_size: f32) -> bool {
    if known_short(lang, &b.text) || lang != Lang::En {
        return false;
    }
    const SMALL: &[&str] = &[
        "i", "a", "no", "oh", "ah", "eh", "uh", "hm", "hmm", "ok", "so", "if", "go", "me", "we", "us", "he", "it", "my", "yes", "yep", "huh",
        "hey", "why", "who", "how", "what", "yo", "ow", "ugh", "tsk", "wow", "you", "her", "him", "run", "die", "see", "now", "and", "but",
        "not", "too", "um", "er", "ha", "heh", "geez", "eek", "ack", "ahh", "ohh", "huh", "aah", "uhh", "mm", "hmph", "pff", "tch", "han",
    ];
    let letters: String = b.text.chars().filter(|c| c.is_alphabetic()).flat_map(|c| c.to_lowercase()).collect();
    let n = letters.chars().count();
    if n <= 3 && !SMALL.contains(&letters.as_str()) {
        return true;
    }
    let chars: Vec<char> = b.text.chars().filter(|c| !c.is_whitespace()).collect();
    let odd = chars.iter().filter(|c| !c.is_alphabetic() && !".,!?'’…-:;\"()~".contains(**c)).count();
    if odd * 10 >= chars.len() * 3 {
        return true;
    }
    let words = b.text.split_whitespace().filter(|w| w.chars().any(|c| c.is_alphabetic())).count();
    if words == 1 && page_size > 0.0 && b.size > page_size * 1.8 && n <= 8 && !SMALL.contains(&letters.as_str()) {
        return true;
    }
    garbled(&b.text)
}

/// Décor ou filigrane lu comme du texte : « ,wnsgqs.coy », « rh'AÜ5 AN oercrw pnrrcrærrov… ».
/// Les noms et les cris en capitales propres (« SHUU KOGA », « KUHAHA ») ne comptent pas comme illisibles.
fn garbled(text: &str) -> bool {
    let dict = en_words();
    let toks: Vec<&str> = text
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 2)
        .collect();
    if toks.is_empty() {
        return false;
    }
    let is_caps = |w: &str| w.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase());
    let is_lower = |w: &str| w.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_lowercase());
    let caps_ctx = toks.iter().filter(|w| is_caps(w)).count() >= toks.iter().filter(|w| is_lower(w)).count();
    let (mut known, mut bad) = (0usize, 0usize);
    for w in &toks {
        let low = w.to_lowercase();
        if dict.contains_key(low.as_str()) || dict_fix(&low).is_some() {
            // un mot de deux lettres (« ro », « an ») se trouve trop facilement pour rassurer
            if low.chars().count() >= 3 {
                known += 1;
            }
            continue;
        }
        let mut cs = w.chars();
        let title = cs.next().map(|c| c.is_uppercase()).unwrap_or(false) && cs.all(|c| !c.is_alphabetic() || c.is_lowercase());
        let odd_inside = w.chars().any(|c| !c.is_alphabetic() && c != '\'' && c != '-');
        let foreign = w.chars().any(|c| c.is_alphabetic() && !c.is_ascii_alphabetic());
        let mixed = !is_caps(w) && !is_lower(w) && !title;
        let lower_among_caps = caps_ctx && is_lower(w);
        let no_vowel = w.chars().filter(|c| c.is_alphabetic()).count() >= 3 && !low.chars().any(|c| "aeiouy".contains(c));
        if odd_inside || foreign || mixed || lower_among_caps || no_vowel {
            bad += 1;
        }
    }
    bad >= 1 && (bad * 2 >= toks.len() || known * 4 <= toks.len())
}

/// Texte anglais en capitales où Windows a lu quelques minuscules (« weRE », « VSlN6 », « uS ») :
/// tout repasse en capitales, et un « l » minuscule y est presque toujours un « I ».
fn caps_normalize(s: &str) -> String {
    let letters = s.chars().filter(|c| c.is_alphabetic()).count();
    let upper = s.chars().filter(|c| c.is_uppercase()).count();
    if letters < 4 || upper * 10 < letters * 6 {
        return s.to_string();
    }
    s.chars().map(|c| if c == 'l' { 'I' } else { c.to_ascii_uppercase() }).collect()
}

fn clean_text(s: &str, lang: Lang) -> String {
    let mut t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if lang == Lang::En {
        // apostrophe typographique (« IT’S ») : la même que l'apostrophe droite pour le dictionnaire
        t = t.replace(['’', '‘'], "'");
        t = t.trim_start_matches(['•', '·', '*', '|', '_', '¦']).trim().to_string();
        // « IHourLater » (légende collée) → « 1 Hour Later »
        static CAMEL: OnceLock<(Regex, Regex)> = OnceLock::new();
        let (camel, one) = CAMEL.get_or_init(|| (Regex::new(r"([a-z])([A-Z])").unwrap(), Regex::new(r"^[Il1]\s?(Hour|Day|Week|Month|Year|Minute|Second)").unwrap()));
        static WORDS: OnceLock<Regex> = OnceLock::new();
        let joined = WORDS.get_or_init(|| Regex::new(r"^[A-Z0-9]?[A-Z][a-z]{2,}(?:[A-Z][a-z]{2,})+$").unwrap());
        if t.split(' ').any(|w| joined.is_match(w)) {
            t = camel.replace_all(&t, "$1 $2").into_owned();
            t = one.replace(&t, "1 $1").into_owned();
        }
        t = caps_normalize(&t);
        // débris du décor lus comme des signes : « CHARCOAL/ / », « ZAP/ », « FORMATION $ WORD »
        t = t
            .split(' ')
            .filter(|w| w.chars().any(|c| c.is_alphanumeric()) || w.chars().all(|c| ".,!?…-—\"'“”«»()~:;".contains(c)))
            .map(|w| if w.chars().any(|c| c.is_alphabetic()) { w.trim_end_matches(['/', '\\', '|']) } else { w })
            .collect::<Vec<_>>()
            .join(" ");
        t = fix_ocr_en(&t);
    }
    if !lang.spaced() {
        // l'OCR insère parfois des espaces entre idéogrammes
        t = t.chars().filter(|c| !c.is_whitespace() || c.is_ascii()).collect();
        t = t.replace("  ", " ");
    }
    t.trim().to_string()
}

/// Nom de site d'un filigrane (« ROKARICOMICS.COM » → rokaricomics), pour reconnaître ses morceaux ailleurs.
pub fn watermark_word(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    let at = ["com", "net", "org"]
        .iter()
        .filter_map(|ext| {
            low.match_indices(&format!(".{ext}")).map(|(i, _)| i).find(|i| !low[i + 4..].starts_with(|c: char| c.is_alphabetic()))
        })
        .min()?;
    let head = low[..at].rsplit(char::is_whitespace).next().unwrap_or("");
    let w: String = head.chars().filter(|c| c.is_alphabetic()).collect();
    (w.chars().count() >= 6).then_some(w)
}

/// Morceau de filigrane lu seul, l'image coupant le reste (« ROKAR » pour ROKARICOMICS.COM).
pub fn watermark_piece(text: &str, marks: &[String]) -> bool {
    let t = text.trim();
    if marks.is_empty() || t.contains(char::is_whitespace) {
        return false;
    }
    let piece: String = t.chars().filter(|c| c.is_alphabetic()).flat_map(|c| c.to_lowercase()).collect();
    if piece.chars().count() < 4 || en_words().get(piece.as_str()).map(|r| *r < 20_000).unwrap_or(false) {
        return false;
    }
    marks.iter().any(|m| m.starts_with(&piece) || (piece.chars().count() >= 6 && m.contains(&piece)))
}

/// Bulle à traduire ? (pas un filigrane de site, pas un bruit d'une lettre)
fn keep(text: &str, lang: Lang) -> bool {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    if letters == 0 || (letters < 2 && lang.spaced()) {
        return false;
    }
    let low = text.to_lowercase();
    if ["http", "www.", ".com", ".net", ".org", ".to/", "discord", "scans", "scantrad", "patreon", "ko-fi"].iter().any(|w| low.contains(w)) {
        return false;
    }
    let (hg, kn, han, lat) = scripts(text);
    match lang {
        Lang::En => lat > 0.5,
        Lang::Ko => hg > 0.2,
        Lang::Ja => kn + han > 0.3,
        Lang::Zh => han > 0.3,
    }
}

fn order(blocks: &mut [Block], lang: Lang) {
    blocks.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal));
    // rangées : un bloc rejoint la rangée en cours si son centre vertical tombe dedans
    let mut row = 0usize;
    let mut rows = vec![0usize; blocks.len()];
    let (mut top, mut bottom) = (f32::MIN, f32::MIN);
    for (i, b) in blocks.iter().enumerate() {
        let c = b.y + b.h / 2.0;
        if i > 0 && c >= top && c <= bottom {
            bottom = bottom.max(b.y + b.h);
        } else {
            if i > 0 {
                row += 1;
            }
            top = b.y;
            bottom = b.y + b.h;
        }
        rows[i] = row;
    }
    let mut keyed: Vec<(usize, Block)> = rows.into_iter().zip(blocks.iter().cloned()).collect();
    let rtl = lang == Lang::Ja;
    keyed.sort_by(|(ra, a), (rb, b)| {
        ra.cmp(rb).then_with(|| {
            let o = a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal);
            if rtl {
                o.reverse()
            } else {
                o
            }
        })
    });
    for (i, (_, b)) in keyed.into_iter().enumerate() {
        blocks[i] = b;
    }
}

// ------------------------------------------------------------------ style de chaque bulle

/// Image en mémoire, pixels BGRA (format de Windows).
pub struct Img<'a> {
    pub w: usize,
    pub h: usize,
    pub px: &'a [u8],
}

impl Img<'_> {
    fn rgb(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.w + x) * 4;
        [self.px[i + 2], self.px[i + 1], self.px[i]]
    }
}

fn lum(c: [u8; 3]) -> f32 {
    0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32
}
fn dist(a: [u8; 3], b: [u8; 3]) -> f32 {
    let d = |i: usize| (a[i] as f32 - b[i] as f32).powi(2);
    (d(0) + d(1) + d(2)).sqrt()
}

/// Couleur la plus fréquente (par paliers de 16) d'une liste, puis moyenne de ce palier.
fn mode(colors: &[[u8; 3]]) -> Option<[u8; 3]> {
    if colors.is_empty() {
        return None;
    }
    let mut buckets: HashMap<(u8, u8, u8), (u32, [u32; 3])> = HashMap::new();
    for c in colors {
        let e = buckets.entry((c[0] >> 4, c[1] >> 4, c[2] >> 4)).or_insert((0, [0; 3]));
        e.0 += 1;
        for i in 0..3 {
            e.1[i] += c[i] as u32;
        }
    }
    let (_, (n, s)) = buckets.into_iter().max_by_key(|(_, (n, _))| *n)?;
    Some([(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8])
}

/// Style d'une bulle, mesuré dans l'image.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Style {
    /// dialogue | cri | narration | libre (texte posé sur le dessin, avec contour)
    pub kind: String,
    pub bg: [u8; 3],
    pub fg: [u8; 3],
    pub outline: Option<[u8; 3]>,
    pub bold: bool,
    /// zone à recouvrir (le texte d'origine) : x, y, largeur, hauteur
    pub cover: [f32; 4],
    /// zone où poser le texte français (l'intérieur de la bulle quand elle est fermée)
    pub area: [f32; 4],
    /// la bulle a été retrouvée en entier
    pub bubble: bool,
    /// contour complet de la bulle (si le français ne tient pas dans l'intérieur, on s'en approche)
    pub outer: [f32; 4],
    /// fond ombré sous le texte : couleurs des quatre coins du cache (haut gauche, haut droite, bas gauche, bas droite)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shade: Option<[[u8; 3]; 4]>,
    /// épaisseur des traits rapportée à la taille des lettres (0 : non mesurée)
    #[serde(skip)]
    pub weight: f32,
    /// intérieur de la bulle retrouvée (x, y, largeur, hauteur) et part qu'il occupe dans ce rectangle
    /// (≈ 0,78 pour un ovale, ≈ 1 pour un encadré) : le français est centré dans la forme, loin du trait
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<[f32; 4]>,
    #[serde(default)]
    pub fill: f32,
}

/// Styles de toutes les bulles d'une page. Le lettrage d'une page est le même d'une bulle à l'autre :
/// la graisse se décide pour la page entière (une bulle aux traits un peu plus fins reste en gras comme ses voisines).
pub fn analyze_page(img: &Img, blocks: &[Block], page_size: f32) -> Vec<Style> {
    let mut styles: Vec<Style> = blocks.iter().map(|b| analyze(img, b, page_size)).collect();
    let mut ws: Vec<f32> = styles.iter().filter(|s| s.weight > 0.0 && s.kind != "libre").map(|s| s.weight).collect();
    if ws.len() >= 2 {
        ws.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let heavy = ws[ws.len() / 2] >= 0.14;
        for s in styles.iter_mut().filter(|s| s.weight > 0.0 && s.kind != "cri") {
            s.bold = if heavy { s.weight >= 0.11 } else { s.weight >= 0.17 };
        }
    }
    styles
}

/// Couleurs des quatre coins d'une zone, prises sur ses bords (haut gauche, haut droite, bas gauche, bas droite).
/// Un coin qui tombe hors de la bulle (trait, dessin) reprend la couleur des bords voisins.
fn corners(img: &Img, r: [f32; 4]) -> Option<[[u8; 3]; 4]> {
    let (w, h) = (img.w, img.h);
    if w < 2 || h < 2 {
        return None;
    }
    let x0 = (r[0].max(0.0) as usize).min(w - 1);
    let y0 = (r[1].max(0.0) as usize).min(h - 1);
    let x1 = ((r[0] + r[2]).max(0.0) as usize).min(w - 1);
    let y1 = ((r[1] + r[3]).max(0.0) as usize).min(h - 1);
    if x1 <= x0 + 8 || y1 <= y0 + 8 {
        return None;
    }
    let (ty, by, lx, rx) = (y0 + 1, y1 - 1, x0 + 1, x1 - 1);
    let qw = ((x1 - x0) * 3 / 10).max(2);
    let qh = ((y1 - y0) * 3 / 10).max(2);
    let corner = |left: bool, top: bool| -> Option<[u8; 3]> {
        let (ry, cx) = (if top { ty } else { by }, if left { lx } else { rx });
        let xs = if left { x0..=x0 + qw } else { x1 - qw..=x1 };
        let ys = if top { y0..=y0 + qh } else { y1 - qh..=y1 };
        let mut v: Vec<[u8; 3]> = xs.map(|x| img.rgb(x, ry)).collect();
        v.extend(ys.map(|y| img.rgb(cx, y)));
        mode(&v)
    };
    let mut c = [corner(true, true)?, corner(false, true)?, corner(true, false)?, corner(false, false)?];
    // coin aberrant (hors de la bulle) : moyenne des deux coins voisins
    let mid = |a: [u8; 3], b: [u8; 3]| [((a[0] as u16 + b[0] as u16) / 2) as u8, ((a[1] as u16 + b[1] as u16) / 2) as u8, ((a[2] as u16 + b[2] as u16) / 2) as u8];
    let near = [(1, 2), (0, 3), (0, 3), (1, 2)];
    for i in 0..4 {
        let (a, b) = near[i];
        let others = [c[a], c[b]];
        if others.iter().all(|o| dist(c[i], *o) > 90.0) && dist(c[a], c[b]) < 90.0 {
            c[i] = mid(c[a], c[b]);
        }
    }
    Some(c)
}

/// Mesure le style d'une bulle : couleurs du fond et du texte, contour, épaisseur, forme.
pub fn analyze(img: &Img, b: &Block, page_size: f32) -> Style {
    let (w, h) = (img.w as f32, img.h as f32);
    let pad = (b.size * 0.35).max(2.0);
    let clamp = |x0: f32, y0: f32, x1: f32, y1: f32| -> (usize, usize, usize, usize) {
        (
            x0.max(0.0).min(w - 1.0) as usize,
            y0.max(0.0).min(h - 1.0) as usize,
            x1.max(0.0).min(w - 1.0) as usize,
            y1.max(0.0).min(h - 1.0) as usize,
        )
    };
    let (cx0, cy0, cx1, cy1) = clamp(b.x - pad, b.y - pad, b.x + b.w + pad, b.y + b.h + pad);
    // fond : pourtour de la zone du texte
    let mut ring = Vec::new();
    let step = ((cx1 - cx0 + cy1 - cy0) / 200).max(1);
    for x in (cx0..=cx1).step_by(step) {
        ring.push(img.rgb(x, cy0));
        ring.push(img.rgb(x, cy1));
    }
    for y in (cy0..=cy1).step_by(step) {
        ring.push(img.rgb(cx0, y));
        ring.push(img.rgb(cx1, y));
    }
    let bg = mode(&ring).unwrap_or([255, 255, 255]);
    // encre : pixels de la zone du texte nettement différents du fond
    let (tx0, ty0, tx1, ty1) = clamp(b.x, b.y, b.x + b.w, b.y + b.h);
    let mut ink = Vec::new();
    let mut total = 0usize;
    let istep = (((tx1 - tx0) * (ty1 - ty0)) / 40_000).max(1);
    let mut k = 0usize;
    for y in ty0..=ty1 {
        for x in tx0..=tx1 {
            k += 1;
            if k % istep != 0 {
                continue;
            }
            total += 1;
            let c = img.rgb(x, y);
            if dist(c, bg) > 90.0 {
                ink.push(c);
            }
        }
    }
    let ink_ratio = ink.len() as f32 / total.max(1) as f32;
    let lbg = lum(bg);
    let dark: Vec<[u8; 3]> = ink.iter().copied().filter(|c| lum(*c) < 80.0).collect();
    let light: Vec<[u8; 3]> = ink.iter().copied().filter(|c| lum(*c) > 190.0).collect();
    let mut outline = None;
    let fg;
    if lbg > 80.0 && lbg < 190.0 && dark.len() * 8 > ink.len() && light.len() * 8 > ink.len() {
        // texte clair cerné de sombre (ou l'inverse) posé sur le dessin
        let (inner, edge) = if light.len() >= dark.len() { (&light, &dark) } else { (&dark, &light) };
        fg = mode(inner).unwrap_or([255, 255, 255]);
        outline = mode(edge);
    } else {
        fg = mode(&ink).unwrap_or(if lbg > 128.0 { [20, 20, 20] } else { [250, 250, 250] });
    }
    let shout_text = b.text.contains("!!") || b.text.contains("!?") || b.text.contains("?!") || b.text.contains('！');
    let caps = b.text.chars().filter(|c| c.is_alphabetic()).count() > 3 && b.text.chars().filter(|c| c.is_alphabetic()).all(|c| !c.is_lowercase());
    let big = page_size > 0.0 && b.size > page_size * 1.6;
    // graisse : épaisseur médiane des traits (longueur des passages d'encre sur une rangée) par rapport à la taille
    let stroke = {
        let mut runs: Vec<usize> = Vec::new();
        let rstep = ((ty1 - ty0) / 40).max(1);
        for y in (ty0..=ty1).step_by(rstep) {
            let mut c = 0usize;
            for x in tx0..=tx1 {
                if dist(img.rgb(x, y), bg) > 90.0 {
                    c += 1;
                } else if c > 0 {
                    runs.push(c);
                    c = 0;
                }
            }
            if c > 0 {
                runs.push(c);
            }
        }
        runs.sort_unstable();
        if runs.is_empty() { 0.0 } else { runs[runs.len() / 2] as f32 }
    };
    let weight = if stroke > 0.0 && b.size >= 8.0 { stroke / b.size } else { 0.0 };
    let bold = if weight > 0.0 { weight >= 0.16 } else { ink_ratio > 0.30 };
    let mut kind = if outline.is_some() {
        "libre"
    } else if lbg < 110.0 && lum(fg) > 150.0 {
        "narration" // à confirmer : un encadré est rectangulaire, une bulle sombre est ovale
    } else if big || (bold && shout_text) || (shout_text && caps && b.text.chars().filter(|c| c.is_alphabetic()).count() < 40) {
        "cri"
    } else {
        "dialogue"
    };
    // cache du texte d'origine : juste autour des lettres (une marge plus large mordrait sur le contour de la bulle)
    let cp = (b.size * 0.22).max(3.0);
    let mut cover = grow([b.x, b.y, b.w, b.h], cp, w, h);
    // bulle blanche ou encadré de narration uni : on retrouve ses bords pour y loger le français
    let outer: [f32; 4];
    let mut shape: Option<[f32; 4]> = None;
    let mut shape_fill = 0.0f32;
    let (area, bubble) = if kind != "libre" && (lbg > 200.0 || kind == "narration") {
        match bubble_region(img, b, bg) {
            Some((r, raw, fill)) => {
                shape = Some(raw);
                shape_fill = fill;
                // tout l'intérieur uni de la bulle, sans jamais toucher son trait (les coins d'une bulle ovale sont exclus)
                let u = union(r, cover);
                let g = safe_grow(img, u, bg, raw[2].max(raw[3]));
                outer = [g[0] + 2.0, g[1] + 2.0, (g[2] - 4.0).max(u[2]), (g[3] - 4.0).max(u[3])];
                if kind == "narration" && fill < 0.88 {
                    kind = "dialogue"; // bulle sombre arrondie : c'est un dialogue
                } else if kind == "dialogue" && fill >= 0.93 && raw[2] > b.w * 1.15 {
                    kind = "narration"; // encadré rectangulaire clair : légende
                }
                // le cache ne dépasse jamais l'intérieur de la bulle
                let x0 = cover[0].max(raw[0]);
                let y0 = cover[1].max(raw[1]);
                let x1 = (cover[0] + cover[2]).min(raw[0] + raw[2]);
                let y1 = (cover[1] + cover[3]).min(raw[1] + raw[3]);
                if x1 > x0 && y1 > y0 {
                    cover = [x0, y0, x1 - x0, y1 - y0];
                }
                (r, true)
            }
            None => {
                // bulle introuvable : on s'écarte du texte seulement tant que le fond reste uni,
                // jamais au-delà du trait de la bulle ou du dessin
                let safe = safe_grow(img, cover, bg, b.size * 0.8);
                outer = safe;
                (safe, false)
            }
        }
    } else if kind == "libre" {
        // texte posé sur le dessin : le français ne prend pas plus de place que l'original
        cover = grow([b.x, b.y, b.w, b.h], pad, w, h);
        outer = cover;
        (cover, false)
    } else {
        // bulle colorée : on s'écarte seulement sur le fond uni
        cover = grow([b.x, b.y, b.w, b.h], pad, w, h);
        let safe = safe_grow(img, cover, bg, b.size * 0.8);
        outer = safe;
        (safe, false)
    };
    // le cache couvre toujours tout le texte d'origine (bulle en dégradé : sa partie sombre aussi)
    cover = union(cover, grow([b.x, b.y, b.w, b.h], (b.size * 0.12).max(2.0), w, h));
    let outer = union(outer, cover);
    // fond qui change d'un coin à l'autre (bulle ombrée, lumière) : le cache suit l'ombre
    let shade = if kind == "libre" {
        None
    } else {
        corners(img, cover)
            .filter(|c| (0..4).any(|i| (i + 1..4).any(|j| dist(c[i], c[j]) >= 20.0)))
            // bulle claire dont un coin du cache tombe sur le dessin (bulle hérissée, ovale étroit) :
            // ce n'est pas une ombre, le cache reste de la couleur de la bulle
            .filter(|c| !(bubble && lbg > 200.0 && c.iter().any(|x| lum(*x) < 110.0)))
    };
    Style { kind: kind.into(), bg, fg, outline, bold: bold || kind == "cri", cover, area, bubble, outer, shade, weight, shape, fill: shape_fill }
}

fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (x0, y0) = (a[0].min(b[0]), a[1].min(b[1]));
    let (x1, y1) = ((a[0] + a[2]).max(b[0] + b[2]), (a[1] + a[3]).max(b[1] + b[3]));
    [x0, y0, x1 - x0, y1 - y0]
}

fn grow(r: [f32; 4], m: f32, w: f32, h: f32) -> [f32; 4] {
    let x0 = (r[0] - m).max(0.0);
    let y0 = (r[1] - m).max(0.0);
    let x1 = (r[0] + r[2] + m).min(w);
    let y1 = (r[1] + r[3] + m).min(h);
    [x0, y0, x1 - x0, y1 - y0]
}

/// Agrandit un rectangle côté par côté tant que la nouvelle rangée (ou colonne) garde la couleur du fond.
fn safe_grow(img: &Img, r: [f32; 4], bg: [u8; 3], m: f32) -> [f32; 4] {
    let (w, h) = (img.w as i64, img.h as i64);
    let (mut x0, mut y0, mut x1, mut y1) = (r[0] as i64, r[1] as i64, (r[0] + r[2]) as i64, (r[1] + r[3]) as i64);
    let clean = |xa: i64, ya: i64, xb: i64, yb: i64| -> bool {
        if xa < 0 || ya < 0 || xb >= w || yb >= h {
            return false;
        }
        let n = (xb - xa).max(yb - ya).max(1);
        let step = (n / 60).max(1);
        let mut i = 0;
        while i <= n {
            let (x, y) = if xa == xb { (xa, ya + i) } else { (xa + i, ya) };
            if dist(img.rgb(x as usize, y as usize), bg) > 60.0 {
                return false;
            }
            i += step;
        }
        true
    };
    let mut open = [true; 4];
    for _ in 0..(m.max(0.0) as usize) {
        if open[0] && clean(x0, y0 - 1, x1, y0 - 1) { y0 -= 1 } else { open[0] = false }
        if open[1] && clean(x0, y1 + 1, x1, y1 + 1) { y1 += 1 } else { open[1] = false }
        if open[2] && clean(x0 - 1, y0, x0 - 1, y1) { x0 -= 1 } else { open[2] = false }
        if open[3] && clean(x1 + 1, y0, x1 + 1, y1) { x1 += 1 } else { open[3] = false }
        if !open.iter().any(|o| *o) {
            break;
        }
    }
    [x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32]
}

/// Intérieur de la bulle : remplissage depuis le texte à travers les pixels de la couleur du fond.
/// Le trait de la bulle est épaissi de quelques pixels avant le remplissage : un contour au pinceau,
/// avec de petites coupures, retient quand même le remplissage.
/// Renvoie None si le remplissage s'échappe (texte posé hors d'une bulle fermée).
/// Bulle où il reste du texte que la lecture n'a pas vu : une ligne oubliée sous celles lues
/// (« I'M HANSLER, » lu, « WHY? » sauté) ou une bulle entière sautée.
#[derive(Debug, Clone)]
pub struct Missed {
    /// zone à relire : x0, y0, x1, y1 en pixels de l'image
    pub r: [usize; 4],
    /// intérieur de la bulle sur une grille de `step` pixels partant de (r[0], r[1]) ; le reste (contour,
    /// dessin autour) est blanchi avant la relecture
    inside: Vec<bool>,
    step: usize,
    gw: usize,
    /// hauteur estimée des lettres non lues (pixels)
    pub size: f32,
    /// quantité d'encre non lue (pixels de la grille)
    pub ink: usize,
}

impl Missed {
    /// Le pixel (x, y) de l'image est-il dans la bulle ?
    pub fn covers(&self, x: usize, y: usize) -> bool {
        if x < self.r[0] || y < self.r[1] {
            return false;
        }
        let (gx, gy) = ((x - self.r[0]) / self.step, (y - self.r[1]) / self.step);
        gx < self.gw && self.inside.get(gy * self.gw + gx).copied().unwrap_or(false)
    }
}

/// Bulles claires (fond presque blanc, fermées par leur contour) qui contiennent de l'encre que les lignes
/// lues ne couvrent pas. Les plus chargées d'abord, `max` au plus. Un passage rapide sur l'image (grille
/// de 2 pixels) ; la relecture elle-même est faite par l'appelant.
pub fn missed_bubbles(img: &Img, lines: &[Line], max: usize) -> Vec<Missed> {
    let s = if img.w * img.h > 1_500_000 { 3 } else { 2 };
    let (gw, gh) = (img.w / s, img.h / s);
    if gw < 20 || gh < 20 || max == 0 {
        return Vec::new();
    }
    let n = gw * gh;
    let mut paper = vec![false; n];
    let mut dark = vec![false; n];
    for gy in 0..gh {
        for gx in 0..gw {
            let c = img.rgb(gx * s + s / 2, gy * s + s / 2);
            let (hi, lo) = (c.iter().max().copied().unwrap_or(0), c.iter().min().copied().unwrap_or(0));
            let l = lum(c);
            // blanc des bulles (la peau, claire elle aussi, est trop colorée)
            paper[gy * gw + gx] = l >= 220.0 && hi - lo <= 24;
            dark[gy * gw + gx] = l < 110.0;
        }
    }
    // encre déjà lue : le rectangle de chaque ligne, un peu élargi (jambages, ponctuation). Une « ligne »
    // démesurée (bruit lu sur tout un pan du dessin) ne couvre rien : elle cacherait une vraie bulle.
    let mut hs: Vec<f32> = lines.iter().map(|l| l.h).collect();
    hs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let tall = hs.get(hs.len() / 2).copied().unwrap_or(0.0) * 3.5;
    let mut read = vec![false; n];
    for l in lines.iter().filter(|l| l.h <= tall.max(60.0)) {
        let (mx, my) = (l.h * 0.5, l.h * 0.3);
        let gx0 = ((l.x - mx).max(0.0) as usize / s).min(gw);
        let gy0 = ((l.y - my).max(0.0) as usize / s).min(gh);
        let gx1 = (((l.x + l.w + mx).max(0.0) as usize).div_ceil(s)).min(gw);
        let gy1 = (((l.y + l.h + my).max(0.0) as usize).div_ceil(s)).min(gh);
        for gy in gy0..gy1 {
            read[gy * gw + gx0..gy * gw + gx1].iter_mut().for_each(|v| *v = true);
        }
    }
    let mut seen = vec![false; n];
    let mut found: Vec<Missed> = Vec::new();
    let mut comp: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..n {
        if !paper[start] || seen[start] {
            continue;
        }
        // une zone de papier d'un seul tenant
        comp.clear();
        seen[start] = true;
        stack.push(start);
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
        while let Some(i) = stack.pop() {
            comp.push(i);
            let (x, y) = (i % gw, i / gw);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            let mut go = |j: usize| {
                if paper[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                go(i - 1);
            }
            if x + 1 < gw {
                go(i + 1);
            }
            if y > 0 {
                go(i - gw);
            }
            if y + 1 < gh {
                go(i + gw);
            }
        }
        let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
        // taille d'une bulle : ni une miette, ni le fond blanc de la page ; touchant au plus un bord
        // (une bulle coupée par le bas de l'image)
        let edges = [x0 == 0, y0 == 0, x1 + 1 == gw, y1 + 1 == gh].iter().filter(|e| **e).count();
        if comp.len() * s * s < 1200 || bw * s < 30 || bh * s < 20 || edges > 1 {
            continue;
        }
        if bw * bh * 100 > n * 35 || bw * 100 > gw * 92 || bh * 100 > gh * 70 || comp.len() * 100 < bw * bh * 35 {
            continue;
        }
        // intérieur : entre le papier le plus à gauche et le plus à droite de chaque ligne, et entre le plus
        // haut et le plus bas de chaque colonne (les lettres sont des trous dans le papier)
        let (mut left, mut right) = (vec![usize::MAX; bh], vec![0usize; bh]);
        let (mut top, mut bottom) = (vec![usize::MAX; bw], vec![0usize; bw]);
        for &i in &comp {
            let (x, y) = (i % gw - x0, i / gw - y0);
            left[y] = left[y].min(x);
            right[y] = right[y].max(x);
            top[x] = top[x].min(y);
            bottom[x] = bottom[x].max(y);
        }
        let mut inside = vec![false; bw * bh];
        let (mut area, mut ink, mut rows, mut runs) = (0usize, 0usize, vec![false; bh], 0usize);
        for y in 0..bh {
            if left[y] == usize::MAX {
                continue;
            }
            let mut was = false;
            for x in left[y]..=right[y] {
                if top[x] == usize::MAX || y < top[x] || y > bottom[x] {
                    was = false;
                    continue;
                }
                inside[y * bw + x] = true;
                area += 1;
                let i = (y + y0) * gw + x + x0;
                let fresh = dark[i] && !read[i];
                if fresh {
                    ink += 1;
                    rows[y] = true;
                    if !was {
                        runs += 1;
                    }
                }
                was = fresh;
            }
        }
        // surtout du papier (pas une case de dessin), et assez d'encre non lue pour faire des lettres
        if area == 0 || comp.len() * 100 < area * 55 || ink * s * s < 150 || ink * 100 > area * 35 {
            continue;
        }
        // hauteur des lettres : la plus longue suite de rangées qui ont de l'encre non lue
        let (mut best, mut run) = (0usize, 0usize);
        for r in &rows {
            run = if *r { run + 1 } else { 0 };
            best = best.max(run);
        }
        // des lettres : plusieurs traits par rangée (un pli de tissu, un trait de visage n'en font qu'un ou deux),
        // sur une hauteur de ligne de texte
        let ink_rows = rows.iter().filter(|r| **r).count().max(1);
        if runs * 10 < ink_rows * 25 || best * s > 64 {
            continue;
        }
        let size = ((best * s) as f32).max(8.0);
        let r = [x0 * s, y0 * s, ((x1 + 1) * s).min(img.w), ((y1 + 1) * s).min(img.h)];
        found.push(Missed { r, inside, step: s, gw: bw, size, ink });
    }
    found.sort_by(|a, b| b.ink.cmp(&a.ink));
    found.truncate(max);
    found
}

/// La relecture d'une bulle garde-t-elle ce que la première lecture y avait trouvé ? (au moins 85 % des
/// lettres, dans l'ordre). Une bulle hérissée relue peut voir ses pointes comme des lettres et perdre
/// les vraies : cette relecture-là est écartée.
pub fn rereading_keeps(old: &str, new: &str) -> bool {
    rereading_keeps_at(old, new, 85)
}

/// Relecture d'une bulle déjà lue (pour corriger des lettres) : elle peut en changer quelques-unes, pas
/// remplacer le texte (80 % des lettres gardées, 60 % pour un texte très court comme « ANP » → AND).
pub fn rereading_fixes(old: &str, new: &str) -> bool {
    let n = old.chars().filter(|c| c.is_alphanumeric()).count();
    rereading_keeps_at(old, new, if n >= 8 { 80 } else { 60 })
}

/// Même chose avec le pourcentage de lettres à garder.
pub fn rereading_keeps_at(old: &str, new: &str, percent: usize) -> bool {
    let flat = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect::<Vec<char>>();
    let (a, b) = (flat(old), flat(new));
    if a.is_empty() {
        return true;
    }
    // plus longue sous-suite commune (textes courts : quelques centaines de lettres au plus)
    let mut row = vec![0usize; b.len() + 1];
    for ca in &a {
        let mut diag = 0;
        for (j, cb) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = if ca == cb { diag + 1 } else { up.max(row[j]) };
            diag = up;
        }
    }
    row[b.len()] * 100 >= a.len() * percent
}

pub fn bubble_region(img: &Img, b: &Block, bg: [u8; 3]) -> Option<([f32; 4], [f32; 4], f32)> {
    let m = (b.w.max(b.h) * 1.2).max(b.size * 4.0);
    let wx0 = (b.x - m).max(0.0) as usize;
    let wy0 = (b.y - m).max(0.0) as usize;
    let wx1 = ((b.x + b.w + m) as usize).min(img.w - 1);
    let wy1 = ((b.y + b.h + m) as usize).min(img.h - 1);
    let (ww, wh) = (wx1 - wx0 + 1, wy1 - wy0 + 1);
    if ww * wh > 2_500_000 {
        return None;
    }
    // barrière : tout ce qui n'est pas le fond, épaissi de r pixels (deux passes, lignes puis colonnes)
    let r = ((b.size * 0.12).round() as usize).clamp(2, 4);
    let mut wall = vec![false; ww * wh];
    for y in 0..wh {
        for x in 0..ww {
            wall[y * ww + x] = dist(img.rgb(x + wx0, y + wy0), bg) >= 48.0;
        }
    }
    let mut tmp = vec![false; ww * wh];
    for y in 0..wh {
        let row = &wall[y * ww..(y + 1) * ww];
        let mut last: isize = -(r as isize) - 1;
        for x in 0..ww {
            if row[x] {
                last = x as isize;
            }
            if x as isize - last <= r as isize {
                tmp[y * ww + x] = true;
            }
        }
        let mut next: isize = (ww + r + 1) as isize;
        for x in (0..ww).rev() {
            if row[x] {
                next = x as isize;
            }
            if next - x as isize <= r as isize {
                tmp[y * ww + x] = true;
            }
        }
    }
    let mut thick = vec![false; ww * wh];
    for x in 0..ww {
        let mut last: isize = -(r as isize) - 1;
        for y in 0..wh {
            if tmp[y * ww + x] {
                last = y as isize;
            }
            if y as isize - last <= r as isize {
                thick[y * ww + x] = true;
            }
        }
        let mut next: isize = (wh + r + 1) as isize;
        for y in (0..wh).rev() {
            if tmp[y * ww + x] {
                next = y as isize;
            }
            if next - y as isize <= r as isize {
                thick[y * ww + x] = true;
            }
        }
    }
    let mut seen = vec![false; ww * wh];
    let mut stack = Vec::new();
    let mut seed = |x: usize, y: usize, stack: &mut Vec<(usize, usize)>| {
        if x < wx0 || y < wy0 || x > wx1 || y > wy1 {
            return;
        }
        let i = (y - wy0) * ww + (x - wx0);
        if !thick[i] && !seen[i] {
            seen[i] = true;
            stack.push((x, y));
        }
    };
    // départ : le fond entre les lettres, sinon juste autour du texte
    let (sx0, sy0) = (b.x.max(0.0) as usize, b.y.max(0.0) as usize);
    let (sx1, sy1) = (((b.x + b.w) as usize).min(img.w - 1), ((b.y + b.h) as usize).min(img.h - 1));
    for y in (sy0..=sy1).step_by(2) {
        for x in (sx0..=sx1).step_by(2) {
            seed(x, y, &mut stack);
        }
    }
    if stack.is_empty() {
        let p = (b.size * 0.5) as usize;
        let (ax0, ay0, ax1, ay1) = (sx0.saturating_sub(p), sy0.saturating_sub(p), sx1 + p, sy1 + p);
        for x in (ax0..=ax1).step_by(2) {
            seed(x, ay0, &mut stack);
            seed(x, ay1, &mut stack);
        }
        for y in (ay0..=ay1).step_by(2) {
            seed(ax0, y, &mut stack);
            seed(ax1, y, &mut stack);
        }
    }
    let (mut minx, mut miny, mut maxx, mut maxy) = (usize::MAX, usize::MAX, 0usize, 0usize);
    let mut touches = [0usize; 4];
    let mut count = 0usize;
    // étendue de chaque rangée et de chaque colonne : le corps de la bulle, sans sa queue
    let (mut rx0, mut rx1) = (vec![usize::MAX; wh], vec![0usize; wh]);
    while let Some((x, y)) = stack.pop() {
        count += 1;
        minx = minx.min(x);
        miny = miny.min(y);
        maxx = maxx.max(x);
        maxy = maxy.max(y);
        let ly = y - wy0;
        rx0[ly] = rx0[ly].min(x);
        rx1[ly] = rx1[ly].max(x);
        if x == wx0 {
            touches[0] += 1;
        }
        if x == wx1 {
            touches[1] += 1;
        }
        if y == wy0 {
            touches[2] += 1;
        }
        if y == wy1 {
            touches[3] += 1;
        }
        let nb = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
        for (nx, ny) in nb {
            if nx < wx0 || nx > wx1 || ny < wy0 || ny > wy1 {
                continue;
            }
            let i = (ny - wy0) * ww + (nx - wx0);
            if seen[i] {
                continue;
            }
            seen[i] = true;
            if !thick[i] {
                stack.push((nx, ny));
            }
        }
    }
    if count == 0 {
        return None;
    }
    // échappé : le fond rejoint largement les bords de la fenêtre (pas une bulle fermée)
    let sides = touches.iter().filter(|t| **t > (ww.min(wh) / 6).max(4)).count();
    if sides >= 1 && (touches[0] > 0 && touches[1] > 0 || touches[2] > 0 && touches[3] > 0) || sides >= 2 {
        return None;
    }
    // le remplissage a été rétréci par la barrière épaissie : on lui rend ces pixels
    let (minx, miny) = (minx.saturating_sub(r).max(wx0), miny.saturating_sub(r).max(wy0));
    let (maxx, maxy) = ((maxx + r).min(wx1), (maxy + r).min(wy1));
    let (bw, bh) = ((maxx - minx) as f32, (maxy - miny) as f32);
    // une bulle reste à l'échelle de son texte (sinon c'est l'espace entre les cases)
    let full = bw >= img.w as f32 * 0.9 && b.w < img.w as f32 * 0.6;
    if full || bw > (b.w * 3.0).max(b.w + b.size * 20.0) || bh > (b.h * 5.0).max(b.h + b.size * 14.0) {
        return None;
    }
    // rectangle inscrit dans un ovale : environ 70 % de sa largeur et de sa hauteur
    let rr = [minx as f32 + bw * 0.15, miny as f32 + bh * 0.15, bw * 0.70, bh * 0.70];
    // au moins la zone du texte d'origine
    let x0 = rr[0].min(b.x);
    let y0 = rr[1].min(b.y);
    let x1 = (rr[0] + rr[2]).max(b.x + b.w);
    let y1 = (rr[1] + rr[3]).max(b.y + b.h);
    let fill = (count as f32 / ((bw + 1.0) * (bh + 1.0)).max(1.0) * 1.15).min(1.0);
    // corps de la bulle : les rangées et les colonnes assez larges (la queue, étroite, n'en fait pas partie) ;
    // c'est autour de son centre que le français est posé
    // (les rangées d'abord : une queue verticale est étroite ; puis les colonnes de ces rangées-là)
    let widest = (0..wh).filter(|y| rx0[*y] != usize::MAX).map(|y| rx1[y] - rx0[y]).max().unwrap_or(0);
    let rows: Vec<usize> = (0..wh).filter(|y| rx0[*y] != usize::MAX && (rx1[*y] - rx0[*y]) * 100 >= widest * 45).collect();
    let body = match (rows.first(), rows.last()) {
        (Some(&ra), Some(&rb)) => {
            let ca = rows.iter().map(|y| rx0[*y]).min().unwrap_or(minx);
            let cb = rows.iter().map(|y| rx1[*y]).max().unwrap_or(maxx);
            let (bx0, bx1) = (ca.saturating_sub(r).max(minx), (cb + r).min(maxx));
            let (by0, by1) = ((ra + wy0).saturating_sub(r).max(miny), (rb + wy0 + r).min(maxy));
            [bx0 as f32, by0 as f32, (bx1 - bx0) as f32, (by1 - by0) as f32]
        }
        _ => [minx as f32, miny as f32, bw, bh],
    };
    Some(([x0, y0, x1 - x0, y1 - y0], body, fill))
}

// ------------------------------------------------------------------ traduction (premier jet)

/// Les scans anglais sont écrits en capitales : on remet une casse de phrase avant de traduire
/// (sinon le traducteur garde des morceaux en capitales). « I » et les sigles courts restent.
pub fn sentence_case(lang: Lang, s: &str) -> String {
    if lang != Lang::En {
        return s.to_string();
    }
    let letters: Vec<char> = s.chars().filter(|c| c.is_alphabetic()).collect();
    let upper = letters.iter().filter(|c| c.is_uppercase()).count();
    if letters.len() < 3 || upper * 10 < letters.len() * 8 {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for w in s.split_inclusive(' ') {
        let core: String = w.chars().filter(|c| c.is_alphabetic()).collect();
        let keep = core == "I" || core.starts_with("I'") || (core.len() >= 2 && core.len() <= 3 && ["OK", "TV", "CEO", "UN", "USA", "VIP", "HP", "MP", "AI"].contains(&core.as_str()));
        let mut lw = if keep && !core.is_empty() {
            w.to_string()
        } else if !core.is_empty() && w.split(|c: char| !c.is_alphanumeric() && c != '-').filter(|x| !x.is_empty()).all(|x| x.split('-').all(looks_romanized)) {
            // nom romanisé (Jaegal, Namgung…) : il garde sa majuscule
            w.split('-').map(|p| { let l = p.to_lowercase(); match l.find(|c: char| c.is_alphabetic()) { Some(i) => format!("{}{}", &l[..i], cap_word(&l[i..])), None => l } }).collect::<Vec<_>>().join("-")
        } else {
            w.to_lowercase()
        };
        if start {
            if let Some(i) = lw.find(|c: char| c.is_alphabetic()) {
                let c = lw[i..].chars().next().unwrap();
                lw = format!("{}{}{}", &lw[..i], c.to_uppercase(), &lw[i + c.len_utf8()..]);
                start = false;
            }
        }
        if lw.trim_end().ends_with(['.', '!', '?', '…']) {
            start = true;
        }
        out.push_str(&lw);
    }
    out.replace(" i ", " I ").replace(" i'", " I'")
}

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

/// Adresse de traduction Google (service sans compte) vers le français.
pub fn google_url(lang: Lang, text: &str) -> String {
    format!("https://translate.googleapis.com/translate_a/single?client=gtx&sl={}&tl={}&dt=t&q={}", lang.google(), target().google(), enc(text))
}

/// Texte traduit d'une réponse de Google (morceaux de phrase recollés).
pub fn parse_google(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let parts = v.get(0)?.as_array()?;
    let s: String = parts.iter().filter_map(|p| p.get(0).and_then(|x| x.as_str())).collect();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Second service de Google (celui de l'extension Chrome) : une traduction par texte envoyé.
pub fn google_url_multi(lang: Lang, texts: &[&str]) -> String {
    let mut u = format!("https://clients5.google.com/translate_a/t?client=dict-chrome-ex&sl={}&tl={}", lang.google(), target().google());
    for t in texts {
        u.push_str("&q=");
        u.push_str(&enc(t));
    }
    u
}

/// Réponse du second service : ["a","b"] (ou [["a","en"],…] quand la langue est devinée).
pub fn parse_google_multi(body: &str, n: usize) -> Option<Vec<String>> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let arr = v.as_array()?;
    let out: Vec<String> = arr
        .iter()
        .filter_map(|x| x.as_str().map(|s| s.to_string()).or_else(|| x.get(0).and_then(|y| y.as_str()).map(|s| s.to_string())))
        .collect();
    (out.len() == n && out.iter().all(|s| !s.trim().is_empty())).then_some(out)
}

// ------------------------------------------------------------------ phrases coupées entre deux bulles

/// Mots qui ne terminent pas une phrase anglaise (« … FOR THE », « … THAT THE FACT WE FELL » + « INTO … »).
/// (Pas les pronoms ni les verbes : « WHAT THE HELL DID YOU », « THAT'S WHAT IT WAS » se terminent bien ainsi.)
const EN_OPEN_END: &[&str] = &[
    "the", "a", "an", "of", "to", "in", "on", "for", "with", "and", "or", "but", "whose", "by", "from", "at", "my", "your",
    "his", "her", "their", "our", "its", "than", "into", "onto", "about", "because", "very",
];
/// Mots qui commencent la suite d'une phrase (« INTO THE YELLOW MYSTERY CHURCH'S TRAP. »).
const EN_OPEN_START: &[&str] = &[
    "into", "onto", "to", "of", "and", "or", "but", "that", "who", "which", "whose", "where", "when", "because", "than", "as",
    "with", "for", "from", "by", "in", "on", "at", "without", "until", "unless", "while", "then",
];

fn first_last_words(t: &str) -> (String, String) {
    let words: Vec<String> = t
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    (words.first().cloned().unwrap_or_default(), words.last().cloned().unwrap_or_default())
}

/// Suites de bulles (déjà rangées dans l'ordre de lecture) qui forment une seule phrase anglaise :
/// la première ne finit pas sa phrase (pas de ponctuation finale et un mot qui appelle une suite,
/// ou une virgule suivie d'un mot de liaison) et la suivante est juste en dessous ou à côté.
/// Traduites ensemble, puis la traduction est répartie entre les bulles.
pub fn chains(lang: Lang, blocks: &[Block]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut i = 0;
    while i < blocks.len() {
        let mut chain = vec![i];
        while lang == Lang::En && chain.len() < 3 {
            let (a, j) = (&blocks[*chain.last().unwrap()], chain.last().unwrap() + 1);
            let Some(b) = blocks.get(j) else { break };
            if continues(a, b) {
                chain.push(j);
            } else {
                break;
            }
        }
        i = chain.last().unwrap() + 1;
        out.push(chain);
    }
    out
}

fn continues(a: &Block, b: &Block) -> bool {
    let (ta, tb) = (a.text.trim(), b.text.trim());
    let words = |t: &str| t.split_whitespace().filter(|w| w.chars().any(|c| c.is_alphabetic())).count();
    if words(ta) < 3 || words(tb) < 2 || known_short(Lang::En, ta) || known_short(Lang::En, tb) || a.vertical || b.vertical {
        return false;
    }
    if a.size <= 0.0 || b.size <= 0.0 || garbled(ta) || garbled(tb) {
        return false;
    }
    // la première bulle finit sa phrase : pas de suite
    if ta.ends_with(['.', '!', '?', '…', '"', '”', ')', ']', ':', ';']) {
        return false;
    }
    // tailles de texte comparables (pas un titre suivi d'une bulle)
    if a.size / b.size > 1.4 || b.size / a.size > 1.4 {
        return false;
    }
    // la suivante vient juste après dans l'ordre de lecture ; dans un webtoon, la suite d'une phrase
    // peut être loin plus bas (relevé : jusqu'à 80 lignes de texte d'écart)
    let s = (a.size + b.size) / 2.0;
    if gap(a.y, a.y + a.h, b.y, b.y + b.h) > 120.0 * s {
        return false;
    }
    // un tiret final est une parole coupée (« … TOO FAR- »), pas une phrase qui continue
    if ta.ends_with(['-', '—', '–']) {
        return false;
    }
    let (_, last) = first_last_words(ta);
    let (first, _) = first_last_words(tb);
    // virgule finale, mot qui appelle une suite, ou suite qui commence par un mot de liaison
    ta.ends_with(',') || EN_OPEN_END.contains(&last.as_str()) || EN_OPEN_START.contains(&first.as_str())
}

/// Répartit la traduction d'une phrase entre ses bulles, en proportion de la longueur du texte d'origine.
/// Coupe sur une espace (de préférence juste après une virgule) ; sans espaces (chinois), entre deux
/// caractères, de préférence après une virgule « ，、 ». Chaque bulle reçoit au moins un mot.
pub fn split_translation(tr: &str, sources: &[&str]) -> Vec<String> {
    let n = sources.len();
    let chars: Vec<char> = tr.trim().chars().collect();
    let len = chars.len();
    if n <= 1 || len == 0 {
        let mut v = vec![tr.trim().to_string()];
        v.resize(n.max(1), String::new());
        return v;
    }
    let spaced = chars.iter().filter(|c| **c == ' ').count() >= n - 1;
    // positions de coupe possibles : la bulle suivante commence en p (l'espace en p est sautée)
    let cands: Vec<usize> = (1..len).filter(|p| if spaced { chars[*p] == ' ' } else { !chars[*p].is_whitespace() && !"，。、！？…,.!?".contains(chars[*p]) }).collect();
    let total: usize = sources.iter().map(|s| s.chars().count().max(1)).sum();
    // une coupe après une virgule est bien plus naturelle : préférée jusqu'à 40 % de la phrase d'écart
    let window = (len * 2 / 5).max(3);
    let mut cuts: Vec<usize> = Vec::new();
    let mut acc = 0usize;
    for (k, s) in sources[..n - 1].iter().enumerate() {
        acc += s.chars().count().max(1);
        let target = acc * len / total;
        let after_punct = |p: usize| p > 0 && matches!(chars[p - 1], ',' | ';' | ':' | '—' | '，' | '、' | '；' | '：');
        let lo = cuts.last().copied().unwrap_or(0);
        // il doit rester assez de positions pour les bulles suivantes
        let left = n - 2 - k;
        let ok: Vec<usize> = cands.iter().copied().filter(|p| *p > lo && cands.iter().filter(|q| **q > *p).count() >= left).collect();
        let Some(best) = ok.into_iter().min_by_key(|p| {
            let d = (*p as isize - target as isize).unsigned_abs();
            if after_punct(*p) && d <= window { d } else { d + window }
        }) else {
            break;
        };
        cuts.push(best);
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    for c in &cuts {
        out.push(chars[start..*c].iter().collect::<String>().trim().to_string());
        start = *c;
    }
    out.push(chars[start..].iter().collect::<String>().trim().to_string());
    out.resize(n, String::new());
    out
}

/// Traduction à ne pas afficher : phrase toute faite que le traducteur du PC invente quand on lui
/// donne du bruit (« Les données sont disponibles sur le site internet de l'Office. »), bégaiement
/// (« ,A ,A ,A ,A »), ou texte bien plus long que l'original. La bulle garde alors son texte d'origine.
pub fn suspicious(src: &str, out: &str) -> bool {
    let low = out.to_lowercase();
    const MADE_UP: &[&str] = &[
        "données sont disponibles", "site internet de l", "tableau ci-après", "émissions de co2", "pour les années 19",
        "les données relatives", "data are available", "the following table", "数据可在",
    ];
    if MADE_UP.iter().any(|m| low.contains(m)) {
        return true;
    }
    let toks: Vec<&str> = out.split_whitespace().collect();
    if toks.len() >= 6 && toks.windows(4).any(|w| w.iter().all(|t| *t == w[0]) && w[0].chars().count() <= 3) {
        return true;
    }
    let (a, b) = (src.chars().filter(|c| !c.is_whitespace()).count(), out.chars().filter(|c| !c.is_whitespace()).count());
    b > a * 4 + 24
}

/// Paquets de bulles à traduire ensemble (une bulle par ligne, adresse de taille raisonnable).
pub fn batches(texts: &[String]) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    let mut len = 0usize;
    for (i, t) in texts.iter().enumerate() {
        let l = enc(t).len() + 3;
        if !cur.is_empty() && len + l > 5000 {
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


// ------------------------------------------------------------------ noms propres (jamais traduits)

/// Mots anglais courants qui ressemblent par hasard à du coréen romanisé (« people », « dungeon »…).
const EN_COMMON: &[&str] = &[
    "adieu", "aeon", "aeration", "aerial", "aero", "aeroplane", "aerosol", "algae", "anaemia", "antennae", "areola", "athenaeum",
    "chameleon", "changeup", "daemon", "deuterium", "dungeon", "eon", "euphoria", "euro", "eureka", "european", "euthanasia",
    "galleon", "geo", "hideout", "ideologue", "leukaemia", "leukemia", "lieu", "lineup", "linoleum", "luncheon", "makeup",
    "masseuse", "mausoleum", "meowing", "meteorite", "milieu", "minutiae", "mouthwatering", "museum", "nebulae", "neo",
    "neoliberal", "neon", "neonatal", "neoprene", "neural", "neuralgia", "neuro", "neuron", "neuronal", "neutral", "neutralise",
    "neutrino", "neutron", "paean", "paella", "paleo", "peon", "people", "petroleum", "pigeon", "pileup", "pupae", "reggae",
    "reopen", "reopening", "reunion", "reunite", "reuniting", "reuptake", "reusable", "reuse", "reusing", "rodeo", "someone",
    "sundae", "takeout", "timeout", "wakeup", "wipeout", "yeoman", "eh", "uh", "huh",
];

/// Noms coréens courants sans signe distinctif (« Murim », « Kim »…).
const KO_KNOWN: &[&str] = &[
    "murim", "sorim", "mudang", "jegal", "namgung", "moyong", "hwangbo", "paeng", "dokgo", "gaebang", "kim", "choi", "yoon",
    "kwon", "ryu", "jung", "chung", "jun", "hyun", "myung", "baek", "cheon", "hwasan", "gonryun", "jeomchang", "jongnam", "gongdong",
];

/// Le mot ressemble-t-il à un nom coréen romanisé (Jaegal, Namgung, Hwasan, Cheondun, Seongsajaeheon) ?
pub fn looks_romanized(word: &str) -> bool {
    static R: OnceLock<(Regex, Regex)> = OnceLock::new();
    let (syl, mark) = R.get_or_init(|| {
        let s = r"(?:kk|tt|pp|ss|jj|ch|g|k|n|d|t|r|l|m|b|p|s|j|h)?(?:yae|yeo|wae|ae|ya|eo|ye|wa|oe|yo|wo|we|wi|yu|eu|ui|a|e|o|u|i)(?:ng|k|n|t|l|m|p|g|b)?";
        (Regex::new(&format!("^(?:{s})+$")).unwrap(), Regex::new(r"eo|eu|ae|gung|hw|gw|^kk|^jj|^ss|^tt|^pp").unwrap())
    });
    let w: String = word.chars().filter(|c| c.is_ascii_alphabetic()).flat_map(|c| c.to_lowercase()).collect();
    if w.chars().count() != word.chars().filter(|c| c.is_alphabetic()).count() {
        return false; // lettres accentuées : pas du coréen romanisé
    }
    if KO_KNOWN.contains(&w.as_str()) {
        return true;
    }
    w.len() >= 3 && !EN_COMMON.contains(&w.as_str()) && syl.is_match(&w) && mark.is_match(&w)
}

fn cap_word(w: &str) -> String {
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
        None => String::new(),
    }
}

/// Les noms de l'original gardent leur forme dans la traduction (« jaegal » → « Jaegal »).
pub fn keep_names(lang: Lang, src: &str, fr: &str) -> String {
    if lang != Lang::En {
        return fr.to_string();
    }
    let mut out = fr.to_string();
    let mut seen = Vec::new();
    for w in src.split(|c: char| !c.is_alphanumeric() && c != '-') {
        let core = w.trim_matches('-');
        if core.len() < 3 || seen.contains(&core.to_lowercase()) || !core.split('-').all(looks_romanized) {
            continue;
        }
        seen.push(core.to_lowercase());
        let name = core.split('-').map(cap_word).collect::<Vec<_>>().join("-");
        if let Ok(re) = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(core))) {
            out = re.replace_all(&out, name.as_str()).into_owned();
        }
    }
    out
}

/// Lecture coréenne d'un nom en hangeul, lisible en français (romanisation révisée) : 제갈 → Jegal, 남궁 → Namgung.
pub fn romanize_ko(s: &str) -> String {
    const INI: [&str; 19] = ["g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h"];
    const MED: [&str; 21] = ["a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu", "ui", "i"];
    const FIN: [&str; 28] = ["", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p", "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t"];
    let mut out = String::new();
    let mut prev_fin = 0usize;
    for c in s.chars() {
        let u = c as u32;
        if !(0xAC00..=0xD7A3).contains(&u) {
            out.push(c);
            prev_fin = 0;
            continue;
        }
        let i = (u - 0xAC00) as usize;
        let (ini, med, fin) = (i / 588, (i % 588) / 28, i % 28);
        // ㄹ + ㄹ → « ll » (달래 → Dallae) ; ㄹ en début de nom → « r »
        let init = if ini == 5 && prev_fin == 8 { "l" } else { INI[ini] };
        out.push_str(init);
        out.push_str(MED[med]);
        out.push_str(FIN[fin]);
        prev_fin = fin;
    }
    cap_word(&out)
}

/// Noms coréens repérés par ce qui les suit (남궁세가, 청명 공자, 당 소저…) : le nom est gardé, lu en coréen.
fn ko_names(text: &str) -> Vec<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let re = R.get_or_init(|| Regex::new(r"([가-힣]{1,3})(소가주|가주|세가|공자|소저|대협|장문인|문주|방주|교주)").unwrap());
    const NOT: &[&str] = &["대", "소", "이", "삼", "사", "오", "일", "그", "저", "노", "태상", "부", "전대", "현"];
    let mut out: Vec<String> = Vec::new();
    for c in re.captures_iter(text) {
        let stem = c[1].to_string();
        if !NOT.contains(&stem.as_str()) && !out.contains(&stem) {
            out.push(stem);
        }
    }
    out
}

// ------------------------------------------------------------------ glossaire (termes protégés)

/// Termes de genre : remplacés par un repère avant Google, puis par leur traduction maison.
fn glossary(lang: Lang) -> &'static [(&'static str, &'static str)] {
    match lang {
        Lang::Ko => &[
            ("제갈세가", "clan Jegal"),
            ("남궁세가", "clan Namgung"),
            ("모용세가", "clan Moyong"),
            ("황보세가", "clan Hwangbo"),
            ("사천당가", "clan Dang du Sacheon"),
            ("하북팽가", "clan Paeng du Habuk"),
            ("당가", "clan Dang"),
            ("팽가", "clan Paeng"),
            ("제갈", "Jegal"),
            ("남궁", "Namgung"),
            ("모용", "Moyong"),
            ("황보", "Hwangbo"),
            ("독고", "Dokgo"),
            ("화산파", "secte Hwasan"),
            ("화산", "Hwasan"),
            ("무당파", "secte Mudang"),
            ("소림사", "temple Sorim"),
            ("소림", "Sorim"),
            ("아미파", "secte Ami"),
            ("곤륜파", "secte Gonryun"),
            ("점창파", "secte Jeomchang"),
            ("종남파", "secte Jongnam"),
            ("청성파", "secte Cheongseong"),
            ("공동파", "secte Gongdong"),
            ("천마신교", "Culte du Démon céleste"),
            ("무림맹", "Alliance du Murim"),
            ("무림", "Murim"),
            ("내공", "énergie interne"),
            ("검기", "aura d'épée"),
            ("검강", "lame d'énergie"),
            ("단전", "dantian"),
            ("기혈", "méridiens"),
            ("혈도", "points vitaux"),
            ("경공", "art du déplacement"),
            ("마교", "Culte démoniaque"),
            ("천마", "Démon céleste"),
            ("정파", "factions orthodoxes"),
            ("사파", "factions hétérodoxes"),
            ("문파", "clan"),
            ("장문인", "chef de clan"),
            ("각성자", "éveillé"),
            ("각성", "éveil"),
            ("헌터", "chasseur"),
            ("게이트", "portail"),
            ("던전", "donjon"),
            ("레이드", "raid"),
            ("길드장", "chef de guilde"),
            ("길드", "guilde"),
            ("마나", "mana"),
            ("마석", "pierre de mana"),
            ("회귀자", "régresseur"),
            ("회귀", "régression"),
            ("빙의", "transmigration"),
            ("환생", "réincarnation"),
            ("상태창", "fenêtre de statut"),
            ("시스템", "Système"),
            ("퀘스트", "quête"),
            ("스킬", "compétence"),
            ("레벨업", "niveau supérieur"),
            ("성좌", "Constellation"),
            ("후원", "parrainage"),
            ("공작가", "maison ducale"),
            ("황태자", "prince héritier"),
            ("황녀", "princesse impériale"),
        ],
        Lang::Ja => &[
            ("冒険者ギルド", "Guilde des aventuriers"),
            ("冒険者", "aventurier"),
            ("魔王", "Roi démon"),
            ("勇者", "Héros"),
            ("聖女", "Sainte"),
            ("魔力", "mana"),
            ("魔法陣", "cercle magique"),
            ("異世界", "autre monde"),
            ("転生", "réincarnation"),
            ("召喚", "invocation"),
            ("ステータス", "statut"),
            ("スキル", "compétence"),
            ("レベル", "niveau"),
            ("ダンジョン", "donjon"),
            ("呪術", "exorcisme"),
            ("呪霊", "fléau"),
            ("忍術", "ninjutsu"),
            ("チャクラ", "chakra"),
            ("鬼", "démon"),
            ("先輩", "senpai"),
            ("後輩", "kōhai"),
        ],
        Lang::Zh => &[
            ("修炼", "cultivation"),
            ("修仙", "cultivation immortelle"),
            ("修士", "cultivateur"),
            ("丹田", "dantian"),
            ("灵气", "qi spirituel"),
            ("真气", "qi véritable"),
            ("灵根", "racine spirituelle"),
            ("经脉", "méridiens"),
            ("宗门", "secte"),
            ("宗主", "chef de secte"),
            ("长老", "Ancien"),
            ("掌门", "chef de secte"),
            ("师尊", "Vénérable Maître"),
            ("师父", "Maître"),
            ("师兄", "frère aîné"),
            ("师姐", "sœur aînée"),
            ("师弟", "frère cadet"),
            ("师妹", "sœur cadette"),
            ("前辈", "aîné"),
            ("道友", "compagnon de la Voie"),
            ("炼气", "Raffinement du qi"),
            ("筑基", "Établissement des fondations"),
            ("金丹", "Noyau d'or"),
            ("元婴", "Âme naissante"),
            ("化神", "Transformation divine"),
            ("渡劫", "Tribulation"),
            ("飞升", "ascension"),
            ("天劫", "tribulation céleste"),
            ("丹药", "pilule"),
            ("法宝", "trésor magique"),
            ("灵石", "pierre spirituelle"),
            ("魔修", "cultivateur démoniaque"),
            ("江湖", "jianghu"),
            ("武林", "monde martial"),
            ("内力", "force interne"),
            ("少主", "jeune maître"),
            ("公子", "jeune seigneur"),
        ],
        Lang::En => &[
            ("Murim Alliance", "Alliance du Murim"),
            ("Heavenly Demon", "Démon céleste"),
            ("Demonic Cult", "Culte démoniaque"),
            ("internal energy", "énergie interne"),
            ("sword aura", "aura d'épée"),
            ("Awakened", "éveillé"),
            ("Awakener", "éveillé"),
            ("hunter", "chasseur"),
            ("Hunter", "Chasseur"),
            ("dungeon break", "débordement de donjon"),
            ("status window", "fenêtre de statut"),
            ("Constellation", "Constellation"),
            ("regressor", "régresseur"),
            ("Young Master", "jeune maître"),
            ("Senior Brother", "frère aîné"),
            ("Senior Sister", "sœur aînée"),
            ("Junior Brother", "frère cadet"),
            ("Junior Sister", "sœur cadette"),
            ("Foundation Establishment", "Établissement des fondations"),
            ("Golden Core", "Noyau d'or"),
            ("Nascent Soul", "Âme naissante"),
            ("Qi Refining", "Raffinement du qi"),
            ("dantian", "dantian"),
        ],
    }
}

/// Repères qui traversent Google sans être traduits.
fn token(i: usize) -> String {
    format!("ZQ{}X", i + 1)
}

/// Remplace les termes du glossaire par des repères. Renvoie le texte et les termes français à remettre.
pub fn protect(lang: Lang, text: &str) -> (String, Vec<String>) {
    // le glossaire donne des termes français : seulement quand on traduit en français
    if target() != Target::Fr {
        return (text.to_string(), Vec::new());
    }
    let mut out = text.to_string();
    let mut terms: Vec<String> = Vec::new();
    for (src, fr) in glossary(lang) {
        let found = if lang == Lang::En {
            let re = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(src))).ok();
            re.map(|r| r.is_match(&out)).unwrap_or(false)
        } else {
            out.contains(src)
        };
        if found && terms.len() < 9 {
            let t = token(terms.len());
            out = if lang == Lang::En {
                Regex::new(&format!(r"(?i)\b{}\b", regex::escape(src))).map(|r| r.replace_all(&out, t.as_str()).into_owned()).unwrap_or(out)
            } else {
                out.replace(src, &format!(" {t} "))
            };
            terms.push(fr.to_string());
        }
    }
    // noms coréens repérés : Google les lirait à la chinoise (Zhuge, Huashan) ou les traduirait
    if lang == Lang::Ko {
        for stem in ko_names(&out) {
            if terms.len() >= 9 {
                break;
            }
            let t = token(terms.len());
            out = out.replace(&stem, &format!(" {t} "));
            terms.push(romanize_ko(&stem));
        }
    }
    (out, terms)
}

/// Remet les termes français à la place des repères. None si un repère a disparu.
pub fn restore<S: AsRef<str>>(text: &str, terms: &[S]) -> Option<String> {
    let mut out = text.to_string();
    for (i, fr) in terms.iter().enumerate() {
        let fr = fr.as_ref();
        let re = Regex::new(&format!(r"(?i)\s*\b{}\b\s*", token(i))).ok()?;
        if !re.is_match(&out) {
            return None;
        }
        out = re.replace_all(&out, format!(" {fr} ").as_str()).into_owned();
    }
    Some(out.split_whitespace().collect::<Vec<_>>().join(" ").replace(" ,", ",").replace(" .", "."))
}

// ------------------------------------------------------------------ expressions courtes

/// Clé de comparaison : sans espaces ni ponctuation, en minuscules.
pub fn key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Ponctuation finale du texte d'origine, en version française.
fn tail(src: &str) -> &'static str {
    let t: String = src.trim_end().chars().rev().take_while(|c| !c.is_alphanumeric()).collect();
    let q = t.contains('?') || t.contains('？');
    let e = t.contains('!') || t.contains('！');
    let dots = t.contains('…') || t.contains("..") || t.contains('⋯');
    let tilde = t.contains(['~', '〜', '～']);
    match (q, e, dots) {
        (true, true, _) => " ?!",
        (true, false, _) => " ?",
        (false, true, _) => " !",
        (false, false, true) => "…",
        _ if tilde => "~",
        _ => ".",
    }
}

/// Bulles courtes très fréquentes, traduites à la main (Google les rend souvent mal).
fn shorts(lang: Lang) -> &'static [(&'static str, &'static str)] {
    match lang {
        Lang::Ko => &[
            ("뭐", "Quoi"),
            ("뭐야", "C'est quoi, ça"),
            ("뭐라고", "Comment ça"),
            ("뭐지", "Qu'est-ce que…"),
            ("뭐하는거야", "Qu'est-ce que tu fabriques"),
            ("뭐하는짓이야", "À quoi tu joues"),
            ("왜", "Pourquoi"),
            ("어", "Hein"),
            ("응", "Ouais"),
            ("네", "Oui"),
            ("예", "Oui"),
            ("아니", "Non"),
            ("아니요", "Non"),
            ("아니야", "Mais non"),
            ("헐", "Sérieux"),
            ("대박", "Trop fort"),
            ("미쳤어", "T'es malade"),
            ("미친", "Malade"),
            ("말도안돼", "C'est pas possible"),
            ("설마", "Ne me dis pas que…"),
            ("잠깐", "Attends"),
            ("잠깐만", "Attends une seconde"),
            ("잠깐만요", "Attendez une seconde"),
            ("기다려", "Attends"),
            ("가자", "On y va"),
            ("가", "Va-t'en"),
            ("꺼져", "Dégage"),
            ("닥쳐", "La ferme"),
            ("조용히해", "Silence"),
            ("죽을래", "Tu veux mourir"),
            ("죽어", "Crève"),
            ("살려줘", "À l'aide"),
            ("살려주세요", "Pitié, aidez-moi"),
            ("도와줘", "Aide-moi"),
            ("괜찮아", "Ça va"),
            ("괜찮아요", "Ça va"),
            ("괜찮으세요", "Vous allez bien"),
            ("고마워", "Merci"),
            ("고마워요", "Merci"),
            ("감사합니다", "Merci beaucoup"),
            ("미안", "Pardon"),
            ("미안해", "Je suis désolé"),
            ("죄송합니다", "Je suis vraiment désolé"),
            ("안녕", "Salut"),
            ("안녕하세요", "Bonjour"),
            ("알았어", "D'accord"),
            ("알겠어", "Compris"),
            ("알겠습니다", "Bien compris"),
            ("그래", "D'accord"),
            ("그래서", "Et alors"),
            ("그게다야", "C'est tout"),
            ("진짜", "Sérieux"),
            ("진짜로", "Pour de vrai"),
            ("정말", "Vraiment"),
            ("정말요", "C'est vrai"),
            ("거짓말", "Menteur"),
            ("젠장", "Merde"),
            ("제기랄", "Bon sang"),
            ("이런", "Oh non"),
            ("아이고", "Oh là là"),
            ("어머", "Oh mon Dieu"),
            ("세상에", "Mon Dieu"),
            ("뭐야이거", "C'est quoi, ce truc"),
            ("누구야", "Qui est là"),
            ("누구세요", "Qui êtes-vous"),
            ("어디야", "T'es où"),
            ("어디가", "Tu vas où"),
            ("빨리", "Vite"),
            ("빨리와", "Viens vite"),
            ("조심해", "Attention"),
            ("피해", "Esquive"),
            ("멈춰", "Arrête"),
            ("그만", "Arrête"),
            ("그만해", "Ça suffit"),
            ("됐어", "Laisse tomber"),
            ("좋아", "Parfait"),
            ("좋아요", "Ça me va"),
            ("싫어", "Pas question"),
            ("싫어요", "Je ne veux pas"),
            ("어떻게", "Comment"),
            ("어떡해", "Qu'est-ce que je fais"),
            ("오빠", "Oppa"),
            ("형", "Grand frère"),
            ("형님", "Grand frère"),
            ("누나", "Grande sœur"),
            ("언니", "Grande sœur"),
            ("선배", "Senpai"),
            ("선배님", "Senpai"),
            ("아저씨", "Monsieur"),
            ("아줌마", "Madame"),
            ("사부님", "Maître"),
            ("주인님", "Maître"),
            ("폐하", "Votre Majesté"),
            ("전하", "Votre Altesse"),
            ("크윽", "Argh"),
            ("크악", "Aaargh"),
            ("으악", "Aaah"),
            ("하아", "Haa…"),
            ("흐음", "Hmm"),
            ("흠", "Hmm"),
            ("후", "Pfiou"),
            ("하하", "Haha"),
            ("ㅋㅋ", "Mdr"),
            ("쳇", "Tch"),
            ("헉", "Gloups"),
        ],
        Lang::Ja => &[
            ("え", "Hein"),
            ("えっ", "Hein"),
            ("は", "Hein"),
            ("はあ", "Hein"),
            ("なに", "Quoi"),
            ("何", "Quoi"),
            ("なんだと", "Comment ça"),
            ("なんで", "Pourquoi"),
            ("どうして", "Pourquoi"),
            ("うん", "Ouais"),
            ("はい", "Oui"),
            ("いいえ", "Non"),
            ("いや", "Non"),
            ("ちがう", "Non, c'est pas ça"),
            ("違う", "Non, c'est pas ça"),
            ("まさか", "Ne me dis pas que…"),
            ("うそ", "C'est pas vrai"),
            ("嘘", "C'est pas vrai"),
            ("ほんと", "Vraiment"),
            ("本当", "Vraiment"),
            ("待って", "Attends"),
            ("待て", "Attends"),
            ("ちょっと待って", "Attends une seconde"),
            ("行くぞ", "On y va"),
            ("行こう", "Allons-y"),
            ("逃げろ", "Fuyez"),
            ("危ない", "Attention"),
            ("黙れ", "La ferme"),
            ("うるさい", "Ferme-la"),
            ("死ね", "Crève"),
            ("助けて", "À l'aide"),
            ("大丈夫", "Ça va"),
            ("大丈夫ですか", "Vous allez bien"),
            ("ありがとう", "Merci"),
            ("ありがとうございます", "Merci beaucoup"),
            ("ごめん", "Pardon"),
            ("ごめんなさい", "Je suis désolé"),
            ("すみません", "Excusez-moi"),
            ("おはよう", "Salut"),
            ("こんにちは", "Bonjour"),
            ("わかった", "D'accord"),
            ("分かった", "D'accord"),
            ("了解", "Bien reçu"),
            ("くそ", "Merde"),
            ("クソ", "Merde"),
            ("ちくしょう", "Bon sang"),
            ("やった", "Ouais"),
            ("すごい", "Incroyable"),
            ("やばい", "Ça craint"),
            ("よし", "Bon"),
            ("さあ", "Allez"),
            ("おい", "Hé"),
            ("ねえ", "Dis"),
            ("先輩", "Senpai"),
            ("お兄ちゃん", "Grand frère"),
            ("お姉ちゃん", "Grande sœur"),
            ("ふん", "Hmpf"),
            ("ちっ", "Tch"),
            ("ぐっ", "Argh"),
            ("うわあ", "Waaah"),
            ("きゃあ", "Kyaaa"),
            ("はは", "Haha"),
        ],
        Lang::Zh => &[
            ("什么", "Quoi"),
            ("啊", "Ah"),
            ("嗯", "Mm"),
            ("哼", "Hmpf"),
            ("是", "Oui"),
            ("是的", "Oui"),
            ("对", "C'est ça"),
            ("不", "Non"),
            ("不是", "Non"),
            ("不要", "Non, arrête"),
            ("为什么", "Pourquoi"),
            ("怎么了", "Qu'est-ce qu'il y a"),
            ("怎么可能", "Impossible"),
            ("不可能", "Impossible"),
            ("等等", "Attends"),
            ("等一下", "Attends une seconde"),
            ("住手", "Arrête"),
            ("闭嘴", "La ferme"),
            ("滚", "Dégage"),
            ("找死", "Tu cherches la mort"),
            ("救命", "À l'aide"),
            ("小心", "Attention"),
            ("快走", "Va-t'en vite"),
            ("快跑", "Cours"),
            ("走吧", "Allons-y"),
            ("好", "D'accord"),
            ("好的", "D'accord"),
            ("好吧", "Bon, d'accord"),
            ("谢谢", "Merci"),
            ("多谢", "Merci beaucoup"),
            ("对不起", "Pardon"),
            ("抱歉", "Désolé"),
            ("没事", "C'est rien"),
            ("没关系", "Ce n'est pas grave"),
            ("你好", "Bonjour"),
            ("师父", "Maître"),
            ("师尊", "Vénérable Maître"),
            ("师兄", "Frère aîné"),
            ("师姐", "Sœur aînée"),
            ("前辈", "Aîné"),
            ("少主", "Jeune maître"),
            ("大胆", "Insolent"),
            ("放肆", "Quelle insolence"),
            ("该死", "Maudit"),
            ("混蛋", "Salaud"),
            ("可恶", "Bon sang"),
            ("天哪", "Mon Dieu"),
            ("哈哈", "Haha"),
            ("呵呵", "Héhé"),
        ],
        Lang::En => &[
            ("what", "Quoi"),
            ("huh", "Hein"),
            ("eh", "Hein"),
            ("han", "Hein"),
            ("hn", "Hein"),
            ("excuseme", "Excusez-moi"),
            ("whatisgoingon", "Qu'est-ce qui se passe"),
            ("whatshappening", "Qu'est-ce qui se passe"),
            ("whoarewe", "Qui on est"),
            ("why", "Pourquoi"),
            ("yes", "Oui"),
            ("yeah", "Ouais"),
            ("no", "Non"),
            ("nope", "Nan"),
            ("wait", "Attends"),
            ("waitaminute", "Attends une minute"),
            ("hey", "Hé"),
            ("oi", "Hé"),
            ("whatthehell", "C'est quoi ce délire"),
            ("whatthe", "C'est quoi ce…"),
            ("damnit", "Bon sang"),
            ("dammit", "Bon sang"),
            ("damn", "Merde"),
            ("shit", "Merde"),
            ("crap", "Mince"),
            ("shutup", "La ferme"),
            ("getlost", "Dégage"),
            ("runaway", "Fuyez"),
            ("run", "Cours"),
            ("watchout", "Attention"),
            ("lookout", "Attention"),
            ("becareful", "Fais attention"),
            ("help", "À l'aide"),
            ("helpme", "Aide-moi"),
            ("areyouokay", "Ça va"),
            ("areyoualright", "Ça va"),
            ("imfine", "Ça va"),
            ("imsure", "C'est sûr"),
            ("if", "Si"),
            ("but", "Mais"),
            ("and", "Et"),
            ("so", "Alors"),
            ("then", "Alors"),
            ("isee", "Je vois"),
            ("iknow", "Je sais"),
            ("idontknow", "Je ne sais pas"),
            ("whatsthis", "Qu'est-ce que c'est"),
            ("whatisit", "Qu'y a-t-il"),
            ("whatsgoingon", "Qu'est-ce qui se passe"),
            ("whoareyou", "Qui es-tu"),
            ("thanks", "Merci"),
            ("thankyou", "Merci"),
            ("sorry", "Pardon"),
            ("imsorry", "Je suis désolé"),
            ("okay", "D'accord"),
            ("ok", "D'accord"),
            ("alright", "D'accord"),
            ("gotit", "Compris"),
            ("understood", "Compris"),
            ("letsgo", "On y va"),
            ("comeon", "Allez"),
            ("noway", "C'est pas possible"),
            ("impossible", "Impossible"),
            ("really", "Vraiment"),
            ("seriously", "Sérieux"),
            ("youbastard", "Espèce d'enfoiré"),
            ("bastard", "Enfoiré"),
            ("stop", "Arrête"),
            ("stopit", "Arrête"),
            ("enough", "Ça suffit"),
            ("die", "Crève"),
            ("ugh", "Argh"),
            ("tsk", "Tch"),
            ("hmph", "Hmpf"),
            ("haha", "Haha"),
            ("master", "Maître"),
            ("youngmaster", "Jeune maître"),
            ("seniorbrother", "Frère aîné"),
            ("yourmajesty", "Votre Majesté"),
            ("yourhighness", "Votre Altesse"),
        ],
    }
}

/// Traduction maison d'une bulle courte, avec sa ponctuation.
/// Réplique courte connue (« WHAT?! », « 뭐야?! »), quelle que soit la langue de l'interface.
pub fn known_short(lang: Lang, src: &str) -> bool {
    short_fr(lang, src).is_some()
}

/// Traduction maison d'une réplique courte : en français seulement (sinon c'est Google qui traduit).
pub fn short(lang: Lang, src: &str) -> Option<String> {
    if target() != Target::Fr {
        return None;
    }
    short_fr(lang, src)
}

fn short_fr(lang: Lang, src: &str) -> Option<String> {
    let (core, decor) = undecorate(src);
    if decor != Decor::default() {
        return short_plain(lang, &core).map(|t| redecorate(&t, &Decor { tilde: false, ..decor })).map(|t| if decor.tilde { format!("{}~", t.trim_end_matches(['.', '~'])) } else { t });
    }
    short_plain(lang, src)
}

fn short_plain(lang: Lang, src: &str) -> Option<String> {
    let k = key(src);
    if k.is_empty() || k.chars().count() > 14 {
        return None;
    }
    let lk = if lang == Lang::En { k.replace('\'', "") } else { k };
    shorts(lang).iter().find(|(s, _)| key(s) == lk).map(|(_, fr)| {
        let fr = fr.trim_end_matches('…');
        let t = tail(src);
        if fr.ends_with("que") || fr.ends_with("ce") {
            format!("{fr}…")
        } else {
            format!("{fr}{t}")
        }
    })
}

// ------------------------------------------------------------------ registre (tu / vous) et oral

/// La phrase d'origine vouvoie-t-elle ? (formes polies du coréen, du japonais, 您 en chinois…)
pub fn formal(lang: Lang, src: &str) -> bool {
    let s = src.trim_end_matches(|c: char| !c.is_alphanumeric());
    match lang {
        Lang::Ko => {
            s.ends_with('요') || ["니다", "니까", "세요", "십시오", "습니까", "십니까", "님"].iter().any(|p| src.contains(p))
        }
        Lang::Ja => ["です", "ます", "ません", "ました", "ください", "でしょう", "ございます", "様"].iter().any(|p| src.contains(p)),
        Lang::Zh => src.contains('您'),
        Lang::En => {
            let l = src.to_lowercase();
            [" sir", "sir,", "sir!", "sir.", "sir?", "madam", "ma'am", "majesty", "highness", "mr.", "mrs.", "my lord", "my lady", "your excellency"].iter().any(|p| l.contains(p))
                || l.starts_with("sir")
        }
    }
}

/// La phrase s'adresse-t-elle à plusieurs personnes ? (alors « vous » reste)
pub fn plural(lang: Lang, src: &str) -> bool {
    match lang {
        Lang::Ko => ["너희", "여러분", "너네", "니들", "당신들"].iter().any(|p| src.contains(p)),
        Lang::Ja => ["お前ら", "お前たち", "あなたたち", "君たち", "皆さん", "みんな", "貴様ら", "てめえら"].iter().any(|p| src.contains(p)),
        Lang::Zh => ["你们", "您们", "大家", "诸位", "各位"].iter().any(|p| src.contains(p)),
        Lang::En => {
            let l = src.to_lowercase();
            ["you guys", "you all", "y'all", "everyone", "you two", "you people", "all of you"].iter().any(|p| l.contains(p))
        }
    }
}

struct Rules {
    list: Vec<(Regex, &'static str)>,
}

fn rx(p: &str) -> Regex {
    Regex::new(p).expect("règle")
}

fn tu_rules() -> &'static Rules {
    static R: OnceLock<Rules> = OnceLock::new();
    R.get_or_init(|| {
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let cap = |w: &str| -> String {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        };
        let verbs: &[(&str, &str)] = &[
            ("êtes", "es"), ("avez", "as"), ("allez", "vas"), ("faites", "fais"), ("pouvez", "peux"), ("voulez", "veux"),
            ("savez", "sais"), ("venez", "viens"), ("revenez", "reviens"), ("devenez", "deviens"), ("tenez", "tiens"),
            ("dites", "dis"), ("voyez", "vois"), ("prenez", "prends"), ("comprenez", "comprends"), ("devez", "dois"),
            ("croyez", "crois"), ("mettez", "mets"), ("connaissez", "connais"), ("attendez", "attends"), ("entendez", "entends"),
            ("répondez", "réponds"), ("sortez", "sors"), ("partez", "pars"), ("dormez", "dors"), ("sentez", "sens"),
            ("vivez", "vis"), ("buvez", "bois"), ("lisez", "lis"), ("écrivez", "écris"), ("suivez", "suis"), ("perdez", "perds"),
            ("battez", "bats"), ("étiez", "étais"), ("aviez", "avais"), ("serez", "seras"), ("aurez", "auras"), ("irez", "iras"),
            ("ferez", "feras"), ("pourrez", "pourras"), ("voudriez", "voudrais"), ("pourriez", "pourrais"), ("seriez", "serais"),
            ("auriez", "aurais"),
        ];
        let mut list: Vec<(Regex, &'static str)> = Vec::new();
        for (v, t) in verbs {
            // « vous êtes » → « tu es » ; « êtes-vous » → « es-tu »
            list.push((rx(&format!(r"\bVous {v}\b")), leak(format!("Tu {t}"))));
            list.push((rx(&format!(r"\bvous {v}\b")), leak(format!("tu {t}"))));
            list.push((rx(&format!(r"\b{v}-vous\b")), leak(format!("{t}-tu"))));
            list.push((rx(&format!(r"\b{}-vous\b", cap(v))), leak(format!("{}-tu", cap(t)))));
        }
        // verbes réguliers en -er : « vous parlez » → « tu parles »
        list.push((rx(r"\bVous ([a-zéèêàâîôûç]+)ez\b"), "Tu ${1}es"));
        list.push((rx(r"\bvous ([a-zéèêàâîôûç]+)ez\b"), "tu ${1}es"));
        // impératifs fréquents (en début de phrase, ou pronominaux partout)
        let imp: &[(&str, &str)] = &[
            ("Attendez", "Attends"), ("Arrêtez", "Arrête"), ("Regardez", "Regarde"), ("Écoutez", "Écoute"), ("Venez", "Viens"),
            ("Partez", "Pars"), ("Fuyez", "Fuis"), ("Courez", "Cours"), ("Reculez", "Recule"), ("Lâchez", "Lâche"),
            ("Montrez", "Montre"), ("Donnez", "Donne"), ("Prenez", "Prends"), ("Faites", "Fais"), ("Dites", "Dis"),
            ("Sortez", "Sors"), ("Restez", "Reste"), ("Revenez", "Reviens"), ("Tenez", "Tiens"), ("Allez-y", "Vas-y"),
            ("Taisez-vous", "Tais-toi"), ("Calmez-vous", "Calme-toi"), ("Dépêchez-vous", "Dépêche-toi"), ("Excusez-moi", "Excuse-moi"),
            ("Pardonnez-moi", "Pardonne-moi"), ("Laissez-moi", "Laisse-moi"), ("Aidez-moi", "Aide-moi"), ("Écartez-vous", "Écarte-toi"),
            ("Levez-vous", "Lève-toi"), ("Asseyez-vous", "Assieds-toi"), ("Rendez-vous", "Rends-toi"),
        ];
        for (a, b) in imp {
            list.push((rx(&format!(r"\b{}\b", regex::escape(a))), b));
            if a.contains('-') {
                list.push((rx(&format!(r"\b{}\b", regex::escape(&a.to_lowercase()))), leak(b.to_lowercase())));
            }
        }
        // questions en -ez-vous : « parlez-vous » → « parles-tu »
        list.push((rx(r"\b([a-zéèêàâîôûç]+)ez-vous\b"), "${1}es-tu"));
        // pronoms et possessifs
        list.push((rx(r"\b((?i:je|il|elle|on|nous|ils|elles|ne|me|qui|que|et)) vous ([aeiouyéèêàh])"), "${1} t'${2}"));
        list.push((rx(r"\b((?i:je|il|elle|on|nous|ils|elles|ne|qui|que|et)) vous\b"), "${1} te"));
        list.push((rx(r"\b((?i:à|pour|avec|de|chez|sans|sur|contre|vers|après|avant|comme|derrière|devant)) vous\b"), "${1} toi"));
        list.push((rx(r"-vous\b"), "-toi"));
        list.push((rx(r"\bvous (le|la|les)\b"), "te ${1}"));
        list.push((rx(r"\bVous\b"), "Tu"));
        list.push((rx(r"\bvous\b"), "tu"));
        list.push((rx(r"\b([Vv])otre ([aeiouyéèêàh])"), "ton ${2}"));
        list.push((rx(r"\bVotre\b"), "Ton"));
        list.push((rx(r"\bvotre\b"), "ton"));
        list.push((rx(r"\bVos\b"), "Tes"));
        list.push((rx(r"\bvos\b"), "tes"));
        list.push((rx(r"\b[Vv]ôtre\b"), "tien"));
        Rules { list }
    })
}

/// Passe du vouvoiement au tutoiement (une personne qu'on connaît).
pub fn tutoyer(s: &str) -> String {
    let mut out = s.to_string();
    for (re, rep) in &tu_rules().list {
        out = re.replace_all(&out, *rep).into_owned();
    }
    // élision après la transformation : « tu es » reste, « te aime » → « t'aime »
    out = rx_static_elide().replace_all(&out, "${1}'${2}").into_owned();
    out
}

fn rx_static_elide() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| rx(r"\b([TtJjMmSs])e ([aeiouyéèêàâh][a-zéèêàâîôûç]*)"))
}

fn oral_rules() -> &'static Rules {
    static R: OnceLock<Rules> = OnceLock::new();
    R.get_or_init(|| {
        let list: Vec<(Regex, &'static str)> = vec![
            (rx(r"\b([Cc])e n'est\b"), "${1}'est"),
            // « n'es-tu pas » → « tu es pas » ; « ne veux-tu pas » → « tu veux pas »
            (rx(r"\b[Nn]'([a-zéèêàâîôûç]+)-tu (pas|plus|jamais|rien)\b"), "tu ${1} ${2}"),
            (rx(r"\b[Nn]e ([a-zéèêàâîôûç]+)-tu (pas|plus|jamais|rien)\b"), "tu ${1} ${2}"),
            // inversion simple dans une question : « veux-tu » → « tu veux »
            (rx(r"\b([a-zéèêàâîôûç]+)-tu\b"), "tu ${1}"),
            (rx(r"\b([A-ZÉÈÊÀ][a-zéèêàâîôûç]+)-tu\b"), "Tu ${1}"),
            // négation sans « ne »
            (rx(r"\b([Jj]e|[Tt]u|[Ii]l|[Ee]lle|[Oo]n|[Ii]ls|[Ee]lles|[Nn]ous|[Çç]a) n'([a-zéèêàâîôûçh][a-zéèêàâîôûç']*) (pas|plus|jamais|rien|personne)\b"), "${1} ${2} ${3}"),
            (rx(r"\b([Jj]e|[Tt]u|[Ii]l|[Ee]lle|[Oo]n|[Ii]ls|[Ee]lles|[Nn]ous|[Çç]a) ne ([a-zéèêàâîôûç][a-zéèêàâîôûç']*) (pas|plus|jamais|rien|personne)\b"), "${1} ${2} ${3}"),
            (rx(r"\b([Jj]e|[Tt]u|[Ii]l|[Ee]lle|[Oo]n|[Ii]ls|[Ee]lles) ne (me|te|se|le|la|les|lui|leur|nous|vous|y|en) "), "${1} ${2} "),
            (rx(r"\b([Jj]e|[Tt]u|[Ii]l|[Ee]lle|[Oo]n|[Ii]ls|[Ee]lles) n'(y|en) "), "${1} ${2} "),
            // « tu es » → « t'es », « tu as » → « t'as »
            (rx(r"\b([Tt])u (es|as|étais|avais)\b"), "${1}'${2}"),
        ];
        Rules { list }
    })
}

/// Français parlé des dialogues : négation sans « ne », questions sans inversion, « t'es ».
pub fn oral(s: &str) -> String {
    let mut out = s.to_string();
    for (re, rep) in &oral_rules().list {
        out = re.replace_all(&out, *rep).into_owned();
    }
    // « je es » n'existe pas : élision « je ai » → « j'ai »
    out = rx_static_elide().replace_all(&out, "${1}'${2}").into_owned();
    // majuscule en début de phrase après une transformation
    capitalize(&out)
}

/// Majuscule à la première lettre, même après une ponctuation d'ouverture (« …mais » → « …Mais »).
fn capitalize(s: &str) -> String {
    match s.char_indices().find(|(_, c)| c.is_alphanumeric()) {
        Some((i, c)) if c.is_lowercase() => format!("{}{}{}", &s[..i], c.to_uppercase(), &s[i + c.len_utf8()..]),
        _ => s.to_string(),
    }
}

/// Tournures raides de la traduction automatique → français naturel de scan.
fn fixes() -> &'static Rules {
    static R: OnceLock<Rules> = OnceLock::new();
    R.get_or_init(|| {
        let pairs: &[(&str, &'static str)] = &[
            (r"(?i)\bil y a eu certaines circonstances\b", "j'ai eu un empêchement"),
            (r"(?i)\bqu'est-ce que c'est que ça\b", "c'est quoi, ça"),
            (r"(?i)\bqu'est-ce que c'est\b", "c'est quoi"),
            (r"(?i)\bque se passe-t-il\b", "qu'est-ce qui se passe"),
            (r"(?i)\bqu'est-ce qui ne va pas\b", "qu'est-ce qui va pas"),
            (r"(?i)\bje ne sais pas\b", "je sais pas"),
            (r"(?i)\bc'est ça\s*\?!", "c'est tout ?!"),
            (r"(?i)\bmon seigneur\b", "monseigneur"),
            (r"(?i)\bfrère aîné\b", "grand frère"),
            (r"(?i)\bsœur aînée\b", "grande sœur"),
            (r"(?i)\bhein\s*\?\s*\?", "hein ?!"),
            (r"\bsi il(s?)\b", "s'il${1}"),
            (r"\bdes ciels\b", "des cieux"),
            (r"\bSi il(s?)\b", "S'il${1}"),
            (r"^\.{1,2}([^\s.…])", "…${1}"),
        ];
        Rules { list: pairs.iter().map(|(p, r)| (rx(p), *r)).collect() }
    })
}

/// Typographie des scans français : points de suspension, espaces fines, guillemets.
pub fn typo(s: &str) -> String {
    let mut out = s.replace("...", "…").replace(". . .", "…").replace("!?", "?!");
    out = out.replace('“', "« ").replace('”', " »");
    static Q: OnceLock<Regex> = OnceLock::new();
    let q = Q.get_or_init(|| rx("\"([^\"]+)\""));
    out = q.replace_all(&out, "« ${1} »").into_owned();
    static S: OnceLock<Regex> = OnceLock::new();
    let sp = S.get_or_init(|| rx(r"\s*([?!;:]+)"));
    out = sp.replace_all(&out, "\u{202F}${1}").into_owned();
    out = out.replace("\u{202F}:", "\u{00A0}:");
    out = out.replace("« ", "«\u{00A0}").replace(" »", "\u{00A0}»");
    // pas d'espace en début de bulle ni après « … » initial
    let out = out.trim_start_matches(['\u{202F}', ' ']).to_string();
    out.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Encode en base64 (pour une image glissée dans une page).
pub fn b64_encode(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Décode une image envoyée par la page (base64, avec ou sans préfixe « data:…;base64, »).
pub fn b64(s: &str) -> Option<Vec<u8>> {
    let s = s.split_once("base64,").map(|(_, d)| d).unwrap_or(s);
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a' + 26) as u32,
            b'0'..=b'9' => (c - b'0' + 52) as u32,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        })
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        acc = (acc << 6) | val(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

// ------------------------------------------------------------------ mémoire des séries

/// Ce que RustNgo retient d'une série : corrections de l'utilisateur, noms, vouvoiement.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Series {
    /// clé de la bulle d'origine → traduction corrigée
    pub phrases: HashMap<String, String>,
    /// orthographe des noms : (forme à remplacer, forme voulue)
    pub names: Vec<(String, String)>,
    /// tout le monde se vouvoie dans cette série
    pub vous: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    pub series: HashMap<String, Series>,
    /// ne plus garder les pages lues (dossier d'étude pour améliorer la traduction)
    pub etude_off: bool,
}

impl Memory {
    pub fn get(&self, series: &str) -> Option<&Series> {
        self.series.get(series)
    }
    /// Retient une correction ; apprend un nom si un seul mot à majuscule a changé.
    pub fn correct(&mut self, series: &str, src: &str, before: &str, after: &str) {
        // 400 séries au plus : une page ne peut pas faire grossir le fichier sans fin
        if !self.series.contains_key(series) && self.series.len() >= 400 {
            return;
        }
        let s = self.series.entry(series.to_string()).or_default();
        let k = key(src);
        if k.is_empty() {
            return;
        }
        if s.phrases.len() < 5000 {
            s.phrases.insert(k, after.trim().to_string());
        }
        let a: Vec<&str> = before.split_whitespace().collect();
        let b: Vec<&str> = after.split_whitespace().collect();
        if a.len() == b.len() {
            let diffs: Vec<(&str, &str)> = a.iter().zip(&b).filter(|(x, y)| x != y).map(|(x, y)| (*x, *y)).collect();
            if diffs.len() == 1 {
                let trim = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '-').to_string();
                let (x, y) = (trim(diffs[0].0), trim(diffs[0].1));
                let upper = |w: &str| w.chars().next().map(|c| c.is_uppercase()).unwrap_or(false);
                if upper(&x) && upper(&y) && x != y && !s.names.iter().any(|(f, _)| *f == x) && s.names.len() < 500 {
                    s.names.push((x, y));
                }
            }
        }
    }
}

/// Bulle traduite : premier jet de Google et version adaptée.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Translated {
    pub raw: String,
    pub fr: String,
    /// d'où vient la version finale : « memoire », « maison » ou « google »
    pub from: String,
}

/// Adaptation maison d'une bulle : mémoire, expressions, noms, registre, oral, typographie.
pub fn adapt(lang: Lang, src: &str, google: &str, kind: &str, series: Option<&Series>) -> Translated {
    if let Some(fr) = series.and_then(|s| s.phrases.get(&key(src))) {
        return Translated { raw: google.to_string(), fr: fr.clone(), from: "memoire".into() };
    }
    // autre langue que le français : la traduction de Google, avec les noms choisis pour la série
    if target() != Target::Fr {
        let mut t = google.trim().to_string();
        if let Some(s) = series {
            for (a, b) in &s.names {
                if let Ok(re) = Regex::new(&format!(r"\b{}\b", regex::escape(a))) {
                    t = re.replace_all(&t, b.as_str()).into_owned();
                }
            }
        }
        return Translated { raw: google.to_string(), fr: capitalize(&t), from: "google".into() };
    }
    let (mut fr, mut from) = match short(lang, src) {
        Some(s) => (s, "maison"),
        None => (google.trim().to_string(), "google"),
    };
    let before = fr.clone();
    for (re, rep) in &fixes().list {
        let n = re.replace_all(&fr, *rep).into_owned();
        fr = n;
    }
    fr = capitalize(&keep_names(lang, src, &fr));
    if let Some(s) = series {
        for (a, b) in &s.names {
            if let Ok(re) = Regex::new(&format!(r"\b{}\b", regex::escape(a))) {
                fr = re.replace_all(&fr, b.as_str()).into_owned();
            }
        }
    }
    if kind != "narration" {
        let vous = series.map(|s| s.vous).unwrap_or(false) || formal(lang, src) || plural(lang, src);
        if !vous {
            fr = tutoyer(&fr);
        }
        if !vous || kind == "cri" {
            fr = oral(&fr);
        }
    }
    fr = typo(&fr);
    if from == "google" && fr != typo(&before) {
        from = "maison";
    }
    Translated { raw: google.to_string(), fr, from: from.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(text: &str, x: f32, y: f32, w: f32, h: f32) -> Line {
        Line { text: text.into(), x, y, w, h }
    }

    #[test]
    fn detection() {
        assert_eq!(detect("지훈아, 어제 왜 안 왔어?"), Some(Lang::Ko));
        assert_eq!(detect("ちょっと待って！"), Some(Lang::Ja));
        assert_eq!(detect("你在干什么？"), Some(Lang::Zh));
        assert_eq!(detect("Wait, what?!"), Some(Lang::En));
        assert_eq!(detect("123 !!"), None);
    }

    #[test]
    fn grouping_horizontal() {
        // deux bulles coréennes de deux lignes, plus un filigrane
        let lines = vec![
            l("왜 안", 300.0, 100.0, 120.0, 30.0),
            l("지훈아, 어제", 280.0, 62.0, 170.0, 30.0),
            l("미안... 사정이", 40.0, 400.0, 180.0, 28.0),
            l("좀 있었어.", 60.0, 436.0, 140.0, 28.0),
            l("ASURASCANS.COM", 10.0, 900.0, 300.0, 20.0),
        ];
        let b = group(&lines, Lang::Ko);
        assert_eq!(b.len(), 2, "{b:?}");
        assert_eq!(b[0].text, "지훈아, 어제 왜 안");
        assert_eq!(b[1].text, "미안... 사정이 좀 있었어.");
        assert!(!b[0].vertical);
    }

    #[test]
    fn grouping_vertical_japanese() {
        // bulle verticale : deux colonnes, lues de droite à gauche
        let lines = vec![l("ちょっと", 200.0, 100.0, 30.0, 120.0), l("待って！", 160.0, 100.0, 30.0, 110.0), l("何？", 40.0, 100.0, 30.0, 60.0)];
        let b = group(&lines, Lang::Ja);
        assert_eq!(b.len(), 2, "{b:?}");
        // la bulle de droite d'abord (manga : de droite à gauche)
        assert_eq!(b[0].text, "ちょっと待って！");
        assert!(b[0].vertical);
        assert_eq!(b[1].text, "何？");
        // caractères isolés empilés en colonne
        let chars = vec![l("待", 100.0, 10.0, 30.0, 30.0), l("っ", 100.0, 44.0, 30.0, 30.0), l("て", 100.0, 78.0, 30.0, 30.0)];
        let b = group(&chars, Lang::Ja);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].text, "待って");
    }

    #[test]
    fn style_and_bubble() {
        // image 200×200 blanche avec une bulle fermée (bord noir) et du texte noir
        let (w, h) = (200usize, 200usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                // fond du dessin : gris moyen
                let mut c = [120u8, 120, 120];
                let (dx, dy) = (x as f32 - 100.0, y as f32 - 100.0);
                let r = (dx * dx / 70.0f32.powi(2) + dy * dy / 50.0f32.powi(2)).sqrt();
                if r < 1.0 {
                    c = [255, 255, 255];
                }
                if (0.97..1.05).contains(&r) {
                    c = [0, 0, 0];
                }
                // texte : deux traits noirs au centre
                if (90..110).contains(&y) && (70..130).contains(&x) && (x / 4) % 2 == 0 {
                    c = [10, 10, 10];
                }
                px[i] = c[2];
                px[i + 1] = c[1];
                px[i + 2] = c[0];
                px[i + 3] = 255;
            }
        }
        let img = Img { w, h, px: &px };
        let b = Block { x: 70.0, y: 90.0, w: 60.0, h: 20.0, text: "안녕".into(), vertical: false, size: 20.0 };
        let st = analyze(&img, &b, 20.0);
        assert_eq!(st.kind, "dialogue");
        assert!(st.bg[0] > 240, "{st:?}");
        assert!(st.fg[0] < 40, "{st:?}");
        assert!(st.bubble, "bulle retrouvée : {st:?}");
        // la zone de texte français couvre l'intérieur de la bulle, plus large que le texte d'origine
        assert!(st.area[2] > 80.0 && st.area[3] > 50.0, "{st:?}");
        assert!(st.area[0] >= 30.0 && st.area[0] + st.area[2] <= 170.0, "{st:?}");
    }

    #[test]
    fn narration_box() {
        let (w, h) = (100usize, 60usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let c = if (20..40).contains(&y) && (20..80).contains(&x) && x % 3 == 0 { [250u8, 250, 250] } else { [30u8, 28, 60] };
                px[i] = c[2];
                px[i + 1] = c[1];
                px[i + 2] = c[0];
                px[i + 3] = 255;
            }
        }
        let img = Img { w, h, px: &px };
        let b = Block { x: 20.0, y: 20.0, w: 60.0, h: 20.0, text: "그날, 옥상에서.".into(), vertical: false, size: 20.0 };
        assert_eq!(analyze(&img, &b, 20.0).kind, "narration");
    }

    #[test]
    fn google_and_batches() {
        let body = r#"[[["Ce jour-là, sur le toit.\n","그날, 옥상에서.\n",null,null,10],["Jihoon, pourquoi n'es-tu pas venu hier ?","지훈아, 어제 왜 안 왔어?",null,null,10]],null,"ko"]"#;
        assert_eq!(parse_google(body).unwrap(), "Ce jour-là, sur le toit.\nJihoon, pourquoi n'es-tu pas venu hier ?");
        assert!(parse_google("<html>").is_none());
        assert!(google_url(Lang::Ko, "지훈아").contains("sl=ko&tl=fr"));
        let texts: Vec<String> = (0..100).map(|i| format!("phrase numéro {i} assez longue pour remplir")).collect();
        let b = batches(&texts);
        assert!(b.len() > 1);
        assert_eq!(b.iter().map(|x| x.len()).sum::<usize>(), 100);
    }

    #[test]
    fn glossary_protection() {
        let (p, terms) = protect(Lang::Zh, "师兄，你的丹田受伤了！");
        assert_eq!(terms, vec!["dantian", "frère aîné"]);
        assert!(p.contains("ZQ1X") && p.contains("ZQ2X"));
        let back = restore("ZQ2X, ton ZQ1X est blessé !", &terms).unwrap();
        assert_eq!(back, "frère aîné, ton dantian est blessé !");
        assert!(restore("ton dantian est blessé", &terms).is_none());
        let (p, terms) = protect(Lang::En, "The Golden Core of my senior brother!");
        assert_eq!(terms.len(), 2);
        assert!(p.contains("ZQ1X") && p.contains("ZQ2X"), "{p}");
    }

    #[test]
    fn adaptation_scene() {
        // la scène d'exemple : premier jet réel de Google, puis adaptation maison
        let cases = [
            ("그날, 옥상에서.", "Ce jour-là, sur le toit.", "narration", "Ce jour-là, sur le toit."),
            ("지훈아, 어제 왜 안 왔어?", "Jihoon, pourquoi n'es-tu pas venu hier ?", "dialogue", "Jihoon, pourquoi t'es pas venu hier\u{202F}?"),
            ("미안... 사정이 좀 있었어.", "Désolé... il y a eu certaines circonstances.", "dialogue", "Désolé… j'ai eu un empêchement."),
            ("그게 다야?! 세 시간이나 기다렸다고!", "C'est ça?! J'ai attendu trois heures !", "cri", "C'est tout\u{202F}?! J'ai attendu trois heures\u{202F}!"),
            ("...말할 수 없어. 아직은.", "...Je ne peux pas vous le dire. Pas encore.", "dialogue", "…Je peux pas te le dire. Pas encore."),
        ];
        for (src, g, kind, want) in cases {
            let t = adapt(Lang::Ko, src, g, kind, None);
            assert_eq!(t.fr, want, "pour {src}");
        }
    }

    #[test]
    fn registre() {
        // poli en coréen : on garde « vous »
        let t = adapt(Lang::Ko, "괜찮으세요?", "Est-ce que vous allez bien ?", "dialogue", None);
        assert_eq!(t.fr, "Vous allez bien\u{202F}?", "court traduit maison");
        let t = adapt(Lang::Ko, "선생님, 어디 가세요?", "Professeur, où allez-vous ?", "dialogue", None);
        assert!(t.fr.contains("allez-vous"), "{}", t.fr);
        // familier : tutoiement et oral
        assert_eq!(tutoyer("Vous êtes fou ? Je vous attendais avec votre frère."), "Tu es fou ? Je t'attendais avec ton frère.");
        assert_eq!(tutoyer("Attendez ! Calmez-vous."), "Attends ! Calme-toi.");
        assert_eq!(oral("Pourquoi n'es-tu pas venu ? Je ne sais pas."), "Pourquoi t'es pas venu ? Je sais pas.");
        assert_eq!(oral("Je n'ai rien vu."), "J'ai rien vu.");
        // pluriel : « vous » reste
        let t = adapt(Lang::Zh, "你们快走！", "Vous partez vite !", "dialogue", None);
        assert!(t.fr.contains("Vous"), "{}", t.fr);
        // 您 : vouvoiement
        assert!(formal(Lang::Zh, "您好"));
        assert!(formal(Lang::Ja, "大丈夫ですか"));
        assert!(!formal(Lang::Ja, "大丈夫か"));
    }

    #[test]
    fn courts() {
        assert_eq!(short(Lang::Ko, "뭐야?!").unwrap(), "C'est quoi, ça ?!");
        assert_eq!(short(Lang::Ja, "ちょっと待って！").unwrap(), "Attends une seconde !");
        assert_eq!(short(Lang::En, "What the hell?!").unwrap(), "C'est quoi ce délire ?!");
        assert_eq!(short(Lang::Zh, "什么？").unwrap(), "Quoi ?");
        assert!(short(Lang::Ko, "지훈아, 어제 왜 안 왔어?").is_none());
        // bégaiement et vague finale gardés autour de la réplique connue
        assert_eq!(short(Lang::En, "WH-WHAT THE—?!").unwrap(), "C-c'est quoi ce…");
        assert_eq!(short(Lang::En, "HAN... ?").unwrap(), "Hein ?");
        assert_eq!(short(Lang::En, "EXCUSE ME~").unwrap(), "Excusez-moi~");
    }

    #[test]
    fn begaiements() {
        let (t, d) = undecorate("Wa... who the hell are you people... ?");
        assert_eq!(t, "Who the hell are you people... ?");
        assert_eq!(d.stutter, Some("... "));
        assert_eq!(redecorate("Qui êtes-vous, bon sang... ?", &d), "Q... Qui êtes-vous, bon sang... ?");
        let (t, d) = undecorate("Wh-what the—?!");
        assert_eq!(t, "What the—?!");
        assert_eq!(redecorate("Quoi... ?!", &d), "Q-quoi... ?!");
        let (t, d) = undecorate("It... it's you!");
        assert_eq!((t.as_str(), d.stutter), ("It's you!", Some("... ")));
        // pas des bégaiements : une vraie suite, une répétition, un mot composé
        assert_eq!(undecorate("No... nothing.").0, "No... nothing.");
        assert_eq!(undecorate("No... no way.").0, "No... no way.");
        assert_eq!(undecorate("A so-so day.").0, "A so-so day.");
        assert_eq!(undecorate("Kids these days talk like t-that...").0, "Kids these days talk like that...");
        let (t, d) = undecorate("Excuse me~");
        assert_eq!((t.as_str(), d.tilde), ("Excuse me", true));
        assert_eq!(redecorate("Excusez-moi.", &d), "Excusez-moi~");
        assert_eq!(redecorate("Bonjour.", &Decor::default()), "Bonjour.");
    }

    #[test]
    fn filigranes() {
        assert_eq!(watermark_word("ROKARICOMICS.COM").as_deref(), Some("rokaricomics"));
        assert_eq!(watermark_word("ROKARICOMI(S.COM").as_deref(), Some("rokaricomis"));
        assert_eq!(watermark_word("VISIT OUR WEBSITE"), None);
        assert_eq!(watermark_word("I'LL GO.COMPLETELY"), None);
        let marks = vec!["rokaricomics".to_string()];
        assert!(watermark_piece("ROKAR", &marks));
        assert!(!watermark_piece("HANSLER", &marks));
        assert!(!watermark_piece("WHO ARE", &marks));
        assert!(!watermark_piece("ROKAR", &[]));
    }

    #[test]
    fn relecture_gardee() {
        assert!(rereading_keeps("I'M HANSLER,", "I’M HANSLER, WHY?"));
        assert!(rereading_keeps("WA... WHO THE HELL ARE YOU", "WH... WHO THE HELL ARE YOU PEOPLE...?"));
        assert!(rereading_keeps("", "WH-WHAT THE—?!"));
        // pointes d'une bulle hérissée lues comme des lettres, le début perdu
        assert!(!rereading_keeps("조심해! 누가 따라오고 있어!", "소 이 즈 신 ㅎ |! , 누가 따라오고 있어! . 혈"));
        // relecture qui corrige des lettres : acceptée ; qui remplace le texte : refusée
        assert!(rereading_fixes("WHAT... IS COINC ON...", "WHAT... IS GOING ON..."));
        assert!(rereading_fixes("ANP", "AND"));
        assert!(!rereading_fixes("조심해! 누가 따라오 고 있어!", "소 이 즈 신 ㅎ |! , 누가 따라오고 있어! . 혈"));
        assert!(ocr_quality(Lang::Ko, "조심해! 누가 따라오 고 있어!") > ocr_quality(Lang::Ko, "소 이 즈 신 ㅎ |! , 누가 따라오고 있어! . 혈"));
    }

    #[test]
    fn memoire() {
        let mut m = Memory::default();
        m.correct("site/serie", "지훈아, 어제 왜 안 왔어?", "Jihoon, pourquoi t'es pas venu hier ?", "Ji-hoon, pourquoi t'es pas venu hier ?");
        let s = m.get("site/serie").unwrap();
        assert_eq!(s.names, vec![("Jihoon".to_string(), "Ji-hoon".to_string())]);
        // la même bulle revient : la correction est reprise telle quelle
        let t = adapt(Lang::Ko, "지훈아, 어제 왜 안 왔어?", "x", "dialogue", Some(s));
        assert_eq!((t.fr.as_str(), t.from.as_str()), ("Ji-hoon, pourquoi t'es pas venu hier ?", "memoire"));
        // une autre bulle : le nom est corrigé
        let t = adapt(Lang::Ko, "지훈아, 가자!", "Jihoon, allons-y !", "dialogue", Some(s));
        assert!(t.fr.starts_with("Ji-hoon"), "{}", t.fr);
    }

    #[test]
    fn noms_gardes() {
        for n in ["JAEGAL", "Namgung", "hwasan", "CHEONDUN", "Mosajaein", "SEONGSAJAEHEON", "Baek", "Murim", "Cheongmyeong"] {
            assert!(looks_romanized(n), "{n}");
        }
        for w in ["PEOPLE", "dungeon", "someone", "the", "gold", "chain", "sword", "neutral", "really", "there", "prepared", "perhaps"] {
            assert!(!looks_romanized(w), "{w}");
        }
        assert_eq!(sentence_case(Lang::En, "THE JAEGAL CLAN WILL NOT FORGIVE YOU."), "The Jaegal clan will not forgive you.");
        let t = adapt(Lang::En, "THE CHEONDUN GOLDEN CHAIN.", "La chaîne dorée cheondun.", "dialogue", None);
        assert!(t.fr.contains("Cheondun"), "{}", t.fr);
        assert_eq!(romanize_ko("제갈"), "Jegal");
        assert_eq!(romanize_ko("남궁"), "Namgung");
        assert_eq!(romanize_ko("청명"), "Cheongmyeong");
        assert_eq!(romanize_ko("달래"), "Dallae");
        let (p, terms) = protect(Lang::Ko, "남궁세가의 청명 공자가 왔다");
        assert!(terms.contains(&"clan Namgung".to_string()), "{terms:?}");
        let (p2, terms2) = protect(Lang::Ko, "청명공자, 어서 오세요");
        assert!(terms2.contains(&"Cheongmyeong".to_string()) && !p2.contains("청명"), "{p2} {terms2:?}");
        assert!(!p.contains("남궁"));
        let (_, t3) = protect(Lang::Ko, "대공자님, 이공자가 왔습니다");
        assert!(t3.is_empty(), "{t3:?}");
    }

    #[test]
    fn second_service() {
        assert_eq!(parse_google_multi(r#"["Bonjour","Où vas-tu?"]"#, 2), Some(vec!["Bonjour".to_string(), "Où vas-tu?".to_string()]));
        assert_eq!(parse_google_multi(r#"[["Bonjour","en"]]"#, 1), Some(vec!["Bonjour".to_string()]));
        assert_eq!(parse_google_multi(r#"["Bonjour"]"#, 2), None);
        assert!(google_url_multi(Lang::En, &["a b", "c"]).ends_with("&q=a%20b&q=c"));
    }

    #[test]
    fn bruit_et_casse() {
        assert_eq!(clean_text("EVEN VSlN6 THAT PRECIOUS", Lang::En), "EVEN USING THAT PRECIOUS");
        assert_eq!(clean_text("THE eveN DISTURBING ONE", Lang::En), "THE EVEN DISTURBING ONE");
        assert_eq!(clean_text("AS MUCH AS 1 TRUSTED YOU", Lang::En), "AS MUCH AS I TRUSTED YOU");
        assert_eq!(clean_text("AMONG VS.", Lang::En), "AMONG US.");
        assert_eq!(clean_text("1 REMEMBER THIS WOUND WELL.", Lang::En), "I REMEMBER THIS WOUND WELL.");
        assert_eq!(clean_text("1 DAY LATER", Lang::En), "1 DAY LATER");
        assert_eq!(clean_text("AT THE AGE OF 12, 1 HAD A DEEP CUT", Lang::En), "AT THE AGE OF 12, I HAD A DEEP CUT");
        assert!(ocr_quality(Lang::En, "EVEN USING THAT") > ocr_quality(Lang::En, "EVEN VSlN6 THAT"));
        assert!(ocr_quality(Lang::En, "THEY WERE PERHAPS") > ocr_quality(Lang::En, "THEY weRE PERHAPS"));
        assert_eq!(clean_text("HMM 2", Lang::En), "HMM?");
        // relevé sur « A Single Father in Another World » (atsu.moe) : C lu pour G, U pour H, A pour H,
        // vague finale lue comme un N, tiret long lu comme un trait d'union
        assert_eq!(clean_text("WHAT... IS COINC ON...", Lang::En), "WHAT... IS GOING ON...");
        assert_eq!(clean_text("MONSTER UUNTERS...", Lang::En), "MONSTER HUNTERS...");
        assert_eq!(clean_text("IS MR. HANSLER OF TUE 24TH WALL GUARD HERE?!", Lang::En), "IS MR. HANSLER OF THE 24TH WALL GUARD HERE?!");
        assert_eq!(clean_text("WHAT ABOUT REINFORCEMENTS?! WAY HAVEN'T THEY COME YET?!", Lang::En), "WHAT ABOUT REINFORCEMENTS?! WHY HAVEN'T THEY COME YET?!");
        assert_eq!(clean_text("THE WAY IS OPEN", Lang::En), "THE WAY IS OPEN");
        assert_eq!(clean_text("EXCUSE MEN", Lang::En), "EXCUSE ME~");
        assert_eq!(clean_text("THEY KILLED THE MEN", Lang::En), "THEY KILLED THE MEN");
        assert_eq!(clean_text("IT'S NOT JUST US-THEY'VE BROKEN THROUGH", Lang::En), "IT'S NOT JUST US—THEY'VE BROKEN THROUGH");
        assert_eq!(clean_text("A WELL-KNOWN X-RAY", Lang::En), "A WELL-KNOWN X-RAY");
        assert_eq!(clean_text("NOT JUST US-THEY’VE BROKEN", Lang::En), "NOT JUST US—THEY'VE BROKEN");
        assert_eq!(clean_text("DO-DON'T TELL ME..!!", Lang::En), "DO-DON'T TELL ME..!!");
        // trois lettres changées sur quatre : ce n'est plus une correction (« UGRC » ≠ HERE)
        assert_eq!(dict_fix("ugrc"), None);
        assert_eq!(clean_text("•I'M STILL HERE", Lang::En), "I'M STILL HERE");
        assert_eq!(clean_text("IHourLater", Lang::En), "1 Hour Later");
        assert_eq!(clean_text("THEY weRE PERHAPS PREPARED", Lang::En), "THEY WERE PERHAPS PREPARED");
        let blk = |t: &str, size: f32| Block { x: 0.0, y: 0.0, w: 50.0, h: size, text: t.into(), vertical: false, size };
        assert!(noise(Lang::En, &blk("QQ", 70.0), 20.0));
        assert!(noise(Lang::En, &blk("ee4/Q", 50.0), 20.0));
        assert!(noise(Lang::En, &blk("Owns.", 54.0), 20.0));
        assert!(!noise(Lang::En, &blk("IF,", 25.0), 20.0));
        assert!(!noise(Lang::En, &blk("NO!", 60.0), 20.0));
        assert!(!noise(Lang::En, &blk("THIS REALLY...", 20.0), 20.0));
    }

    #[test]
    fn lecture_anglaise() {
        assert_eq!(fix_ocr_en("BVT IT'S NOT THAT THERE'S NO OTHER WAY."), "BUT IT'S NOT THAT THERE'S NO OTHER WAY.");
        assert_eq!(fix_ocr_en("YOV MVST GO NOW"), "YOU MUST GO NOW");
        assert_eq!(fix_ocr_en("I HAVE NEVER SEEN"), "I HAVE NEVER SEEN");
        assert_eq!(fix_ocr_en("G0LD"), "GOLD");
        // phrase coupée en deux bulles : traduite ensemble, puis répartie
        let b = |y: f32, t: &str| Block { x: 100.0, y, w: 300.0, h: 60.0, text: t.into(), vertical: false, size: 20.0 };
        let page = [
            b(0.0, "THE EVEN DISTURBING ONE IS THAT THE FACT WE FELL"),
            b(700.0, "INTO THE YELLOW MYSTERY CHURCH'S TRAP."),
            b(1400.0, "WHAT THE HELL DID YOU"),
            b(2000.0, "I REMEMBER IT EXACTLY, AS IT WAS THE FIRST TIME."),
            b(2600.0, "BUT THERE'S STILL SUCH A THING AS GOING TOO FAR-"),
            b(3200.0, "ANOTHER SWORDSMAN..."),
        ];
        assert_eq!(chains(Lang::En, &page), vec![vec![0, 1], vec![2], vec![3], vec![4], vec![5]]);
        let p = split_translation("Ce qui est encore plus inquiétant, c'est que nous soyons tombés dans le piège de l'église.", &[&page[0].text, &page[1].text]);
        assert_eq!(p.len(), 2);
        assert!(p.iter().all(|x| !x.is_empty()), "{p:?}");
        assert_eq!(p.join(" "), "Ce qui est encore plus inquiétant, c'est que nous soyons tombés dans le piège de l'église.");
        let z = split_translation("更令人不安的是，我们竟然掉进了黄色神秘教会的陷阱。", &["THE EVEN DISTURBING ONE IS THAT", "INTO THE TRAP."]);
        assert!(z.iter().all(|x| !x.is_empty()) && z.concat() == "更令人不安的是，我们竟然掉进了黄色神秘教会的陷阱。", "{z:?}");
        assert!(z[0].ends_with('，'), "{z:?}");
        // relevés sur les pages gardées pour l'étude
        assert_eq!(fix_ocr_en("WHAT TAUGHT MG IN THE PAST WAS AN OLD BOOK THAT I ACCIDENTALLY STUMGLEP UPON."), "WHAT TAUGHT ME IN THE PAST WAS AN OLD BOOK THAT I ACCIDENTALLY STUMBLED UPON.");
        assert_eq!(fix_ocr_en("THE OLD 800K"), "THE OLD BOOK");
        assert_eq!(fix_ocr_en("BUT THERE'S STILL SUCG A THING"), "BUT THERE'S STILL SUCH A THING");
        assert_eq!(fix_ocr_en("T SENSE NO MANA FROM YOU."), "I SENSE NO MANA FROM YOU.");
        assert_eq!(fix_ocr_en("STRENGTH ALONE TS JUSTICE"), "STRENGTH ALONE IS JUSTICE");
        assert_eq!(fix_ocr_en("BEFORE MV FLAME"), "BEFORE MY FLAME");
        assert_eq!(fix_ocr_en("YOU MEAN TME"), "YOU MEAN THE");
        assert_eq!(fix_ocr_en("A WEAKLING MRG NO MANA"), "A WEAKLING MRG NO MANA");
        // avec les mots voisins
        // « GUILT » est un vrai mot et « BUILT UP » n'est pas assez courant pour le contredire : il reste
        assert_eq!(fix_ocr_en("EVERYTHING I GUILT UP BEFORE MY RETURN."), "EVERYTHING I GUILT UP BEFORE MY RETURN.");
        assert_eq!(fix_ocr_en("SMUT UP AND SERVE ME."), "SHUT UP AND SERVE ME.");
        assert_eq!(fix_ocr_en("IF WE CAN 60 BACK ALIVE.."), "IF WE CAN GO BACK ALIVE..");
        assert_eq!(fix_ocr_en("ONE MUS BE KNOWLEDGEABLE"), "ONE MUST BE KNOWLEDGEABLE");
        assert_eq!(fix_ocr_en("THIS TROUBLESO ME"), "THIS TROUBLESOME");
        assert_eq!(fix_ocr_en("BUT WHY, HOW DID THAT HAPPEN...?"), "BUT WHY, HOW DID THAT HAPPEN...?");
        assert_eq!(fix_ocr_en("YOU'LL FACE ME?"), "YOU'LL FACE ME?");
        assert_eq!(fix_ocr_en("ABOUT 60 PEOPLE CAME"), "ABOUT 60 PEOPLE CAME");
        assert_eq!(fix_ocr_en("IT'S A BLADE THAT KILLS MANA."), "IT'S A BLADE THAT KILLS MANA.");
        assert!(suspicious("RS WERE AN'/ SWORDSMAN", "Les données sont disponibles sur le site internet de l'Office."));
        assert!(suspicious("rh'AÜ5 AN oercrw", ",A ,A ,A ,A ,A ,A ,A ,A"));
        assert!(!suspicious("WHAT A WASTE.", "Quel gâchis."));
        assert_eq!(clean_text("TURN YOU INTO CHARCOAL/ /", Lang::En), "TURN YOU INTO CHARCOAL");
        assert_eq!(fix_ocr_en("\"SEVERIN& SLAVE.\""), "\"SEVERING SLAVE.\"");
        assert_eq!(fix_ocr_en("WHAT IF WE CAN'T GET OVT EVEN VSIN6 THAT"), "WHAT IF WE CAN'T GET OUT EVEN USING THAT");
        assert_eq!(fix_ocr_en("THE 1ST TIME, LEVEL 5"), "THE 1ST TIME, LEVEL 5");
        assert_eq!(fix_ocr_en("I'M SVRE... OVER"), "I'M SURE... OVER");
        let t = adapt(Lang::En, "...BUT WHAT IF THERE IS A WAY?", "...mais si il y a un moyen ?", "dialogue", None);
        assert_eq!(t.fr, "…Mais s'il y a un moyen\u{202F}?");
        let t = adapt(Lang::En, "..BUT IF THERE'S A WAY?", ".mais si il y a un moyen ?", "dialogue", None);
        assert_eq!(t.fr, "…Mais s'il y a un moyen\u{202F}?");
        assert_eq!(short(Lang::En, "I'M SURE...").as_deref(), Some("C'est sûr…"));
    }

    #[test]
    fn casse_anglaise() {
        assert_eq!(sentence_case(Lang::En, "EVERYONE, PLEASE LISTEN TO WHAT I'M ABOUT TO SAY."), "Everyone, please listen to what I'm about to say.");
        assert_eq!(sentence_case(Lang::En, "GREAT. THEN I..."), "Great. Then I...");
        assert_eq!(sentence_case(Lang::En, "Normal text stays."), "Normal text stays.");
        assert_eq!(sentence_case(Lang::Ko, "지훈아"), "지훈아");
    }

    #[test]
    fn texte_illisible() {
        for g in [",wnsgqs.coy", "rh'AÜ5 AN oercrw pnrrcrærrov PASS FOR 775 hYAzujrv", "r PRE7UNPEP ro ugrc", "ro CROSS wrrte V&EWP/", "ftv rrgE..."] {
            assert!(garbled(g), "{g}");
        }
        for ok in ["SHUU KOGA", "HYAKUJIN TAIRAN [SPECIAL CASE] BLADE NUMBER 101 SHUU KOGA", "RUR UEANS HE REUV", "FLAMES... WERE EXTINéUßHEP..„..",
            "Hello there, how are you?", "KUHAHA!", "COME ANP KILL ME SOON.", "Namgung Jin"] {
            assert!(!garbled(ok), "{ok}");
        }
    }

    #[test]
    fn lettres_mal_lues() {
        let f = fix_ocr_en;
        assert_eq!(f("YOU REALLY KEPT ME WAITIN&."), "YOU REALLY KEPT ME WAITING.");
        assert_eq!(f("COME ANP KILL ME SOON."), "COME AND KILL ME SOON.");
        assert_eq!(f("THE MANA INSIPE YOUR BOPY,"), "THE MANA INSIDE YOUR BODY,");
        assert_eq!(f("TO PAY FOR THE PAMA&ES"), "TO PAY FOR THE DAMAGES");
        assert_eq!(f("I TOLD YOU, PIPN'T I?"), "I TOLD YOU, DIDN'T I?");
        assert_eq!(f("HOW EXCITIN&, SHULI."), "HOW EXCITING, SHULI.");
        assert_eq!(f("ENOU&H TALKIN&."), "ENOUGH TALKING.");
        // vrais mots et noms : rien ne change
        // « HEAP » est un vrai mot, mais « COOL YOUR » appelle HEAD ; « A HEAP OF » le garde
        assert_eq!(f("COOL YOUR HEAP."), "COOL YOUR HEAD.");
        assert_eq!(f("A HEAP OF GOLD."), "A HEAP OF GOLD.");
        assert_eq!(f("PARK JAEPIL, PROP IT UP"), "PARK JAEPIL, PROP IT UP");
        assert_eq!(f("YOU & ME"), "YOU & ME");
    }

    #[test]
    fn base64() {
        assert_eq!(b64("data:image/png;base64,SGVsbG8gUnVzdE5nbw==").unwrap(), b"Hello RustNgo");
        assert_eq!(b64("TWE=").unwrap(), b"Ma");
        assert!(b64("@@@").is_none());
    }

    #[test]
    fn typographie() {
        assert_eq!(typo("Quoi?! \"Non\"... Attends : là"), "Quoi\u{202F}?! «\u{00A0}Non\u{00A0}»… Attends\u{00A0}: là");
    }
}

#[cfg(test)]
mod b64_tests {
    #[test]
    fn aller_retour_base64() {
        for s in [&b"a"[..], b"ab", b"abc", b"RustNgo \xff\x00\x10"] {
            assert_eq!(super::b64(&super::b64_encode(s)).unwrap(), s);
        }
        assert_eq!(super::b64_encode(b"Man"), "TWFu");
    }
}
