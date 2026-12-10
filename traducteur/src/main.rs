//! RustNgo Traducteur : traduction sur l'ordinateur, sans service en ligne ni limite, vers le français,
//! l'anglais ou le chinois (la langue de l'interface de RustNgo).
//!
//! Modèles OPUS-MT (université d'Helsinki), architecture Marian, exécutés sur le processeur par
//! ONNX Runtime en 8 bits. Tout passe par l'anglais : coréen, japonais, chinois et les autres langues
//! → anglais, puis anglais → français ou chinois.
//!
//! Dialogue avec RustNgo : une demande JSON par ligne sur l'entrée, une réponse JSON par ligne en sortie.
//!   {"id":1,"op":"translate","src":"auto","tgt":"fr","texts":["…"]}  → {"id":1,"ok":true,"out":["…"],"src":"en","ms":120}
//!   (« tgt » : "fr" par défaut, "en" ou "zh", rappelé dans la réponse ; un texte déjà dans la langue
//!   voulue revient à null)
//!   {"id":2,"op":"status"}                                → modèles présents et chargés
//!   {"id":3,"op":"download","models":["en-fr"]}           → progression puis {"ok":true}
//!   {"id":4,"op":"bench"}                                 → vitesse mesurée sur ce PC
//! Les modèles sont déchargés après quelques minutes sans demande (la mémoire revient au système).

use ort::session::{Session, SessionInputValue, SessionOutputs};
use ort::value::{DynValue, Tensor};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type Res<T> = Result<T, String>;

const REPO: &str = "https://huggingface.co/Xenova";
const FILES: &[&str] = &["config.json", "tokenizer.json", "onnx/encoder_model_quantized.onnx", "onnx/decoder_model_merged_quantized.onnx"];
/// Paires disponibles (nom court → dépôt) ; toutes vers l'anglais, puis l'anglais vers le français.
const PAIRS: &[(&str, &str)] = &[
    ("en-fr", "opus-mt-en-fr"),
    ("ko-en", "opus-mt-ko-en"),
    ("ja-en", "opus-mt-ja-en"),
    ("zh-en", "opus-mt-zh-en"),
    ("mul-en", "opus-mt-mul-en"),
    ("en-zh", "opus-mt-en-zh"),
];
/// Version figée de chaque dépôt et empreinte SHA-256 de chaque fichier (dans l'ordre de FILES) :
/// un fichier modifié en route ou sur le serveur est refusé au lieu d'être chargé.
const PINNED: &[(&str, &str, [&str; 4])] = &[
    ("opus-mt-en-fr", "28726206f80896b90035bd99cccd5cc1e151f916", [
        "b522b73fcc86f77981349c1df2a2e041eed0dbcbea4acf2635019cf21d51ffc0",
        "8391785c1a2139e7af4678571ccd8dc654ecbb72e4be186940f65d7c604f0246",
        "0a81bdba62f53223740a8c6c6f58e716eba8ea1f92dfa569caf27ed5e3b6a0f7",
        "333b244bce16023df04541c8cf9fd60aec9b0569da393c4b831d561897b0bda8",
    ]),
    ("opus-mt-ko-en", "d9fa1ac6008242100fecb4fff9b0a5917a1be81f", [
        "8260080db48141328ae198ede2b25483fa4a6f46dc2859784d6e21c188865e43",
        "147a41edd62b08c79be8cfe6d3102ad19d8a964ac061b4bd6840ac45d0112011",
        "210e1d2cb5b457cdeeffe288099cc9d1df9f13c35dc3d39fde4ba252af877380",
        "e131732653a6d3cec42a8b65f8844980042b036bdaca931446bc4b3530bc3506",
    ]),
    ("opus-mt-ja-en", "1a906cfaaf7c8f4193f67f5885c082aa6dbd9d16", [
        "d35476f1d3858883feec67e5a63ddc387452a70fda9c8e26db99c71aa2ad6a34",
        "770ff2855437cf44f1f110550c5a9dca773253a167aeac36076b2073d259aa3b",
        "345262b16bcdda1468b0f3380c112b7ce79f731176b4b1d21f6edd5b2ae0d25c",
        "b304d0014e4e1575437b6af95467b6cb54405d923732d8359113bd6dbbee93c0",
    ]),
    ("opus-mt-zh-en", "39d480d52a9ea3065a1f117adfe4dbc55de10e6f", [
        "293d318fce41dbf04114eac45037bb88a32d7c4ee21011a75e24a8b98ca45ad1",
        "b306d0301cf280bfd647d7067b5ade2a97b987e6d678df110703c002433643ff",
        "84d5e171b626bc8b6b220d022ac58696e9528c25deeacca62b5cbf4364547a99",
        "c6b7f04ff1ba0fbd1bf6852599b4c0cad6fe512d57cd887f44ef36cf705424cb",
    ]),
    ("opus-mt-en-zh", "046f55aec303cdee3e0318604406d4df20f1e8ea", [
        "4727d1229a04f95bf6f39abf949d8080615433d99d6ebd85f81c09edd247d5fa",
        "d0c7da27056e8f42adce9e76d8e792e5daa64e15f5acd2e7aabf0121877dd4c1",
        "d3b7912bf6a9bd27e4c074c2df91d4ff3d5b4bc5f7f6c8d7cc9c805c98fbafee",
        "023be4f841f4c47cd65fffcbaa81c0d99d7f7e0138f7ba0e03fa220a4e688aff",
    ]),
    ("opus-mt-mul-en", "72a05e47cee89c718a9db4dc70d02fef3bc39de8", [
        "115093532b9893a6e3ec64951db15bafbad200f34929304f9570c3cd7f1dff94",
        "7ae61d18c438de0cf069a5cd25edc0d9d899353d710bf0e774819f97201049b9",
        "5ce609a524375dbdd9c66b62b82b41abc667799022667ce424f20c245bd56925",
        "6add167a0cd3f78aa298b8f927d2e8645e33cb17df11e92967f0c5b5703c8c4d",
    ]),
];

/// Empreinte SHA-256 d'un fichier (lu par morceaux, sans le charger en entier).
fn sha256_file(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Fichiers d'un modèle conformes à leur empreinte ; un fichier abîmé est retiré (il sera retéléchargé).
/// Vérifié une fois, puis noté dans « verifie.txt ».
fn verify_model(dir: &Path, repo: &str) -> Res<()> {
    let Some((_, rev, sums)) = PINNED.iter().find(|(r, _, _)| *r == repo) else { return Ok(()) };
    let mark = dir.join("verifie.txt");
    if std::fs::read_to_string(&mark).map(|t| t.trim() == *rev).unwrap_or(false) {
        return Ok(());
    }
    for (f, sum) in FILES.iter().zip(sums.iter()) {
        let p = dir.join(Path::new(f).file_name().unwrap_or_default());
        if sha256_file(&p).as_deref() != Some(*sum) {
            let _ = std::fs::remove_file(&p);
            return Err(format!("modèle abîmé ({f}) : nouveau téléchargement nécessaire"));
        }
    }
    let _ = std::fs::write(&mark, rev);
    Ok(())
}

fn e<E: std::fmt::Display>(x: E) -> String {
    x.to_string()
}

// ------------------------------------------------------------------ un modèle Marian

struct Marian {
    enc: Session,
    dec: Session,
    tok: tokenizers::Tokenizer,
    start: i64,
    eos: i64,
    pad: i64,
    layers: usize,
    heads: usize,
    head_dim: usize,
    used: Instant,
}

impl Marian {
    fn load(env: &ort::environment::Environment, dir: &Path, threads: usize) -> Res<Marian> {
        let cfg: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("config.json")).map_err(e)?).map_err(e)?;
        // le fichier du tokeniseur porte une normalisation vide : on la remplace par NFKC (celle de SentencePiece)
        let mut tj: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("tokenizer.json")).map_err(e)?).map_err(e)?;
        if tj["normalizer"]["type"] == "Precompiled" && tj["normalizer"]["precompiled_charsmap"].is_null() {
            tj["normalizer"] = json!({"type": "NFKC"});
        }
        let tok = tokenizers::Tokenizer::from_bytes(tj.to_string().as_bytes()).map_err(e)?;
        let open = |f: &str| -> Res<Session> {
            Session::builder(env)
                .map_err(e)?
                .with_intra_threads(threads)
                .map_err(e)?
                .with_inter_threads(1)
                .map_err(e)?
                .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)
                .map_err(e)?
                .commit_from_file(dir.join(f))
                .map_err(e)
        };
        let layers = cfg["decoder_layers"].as_u64().unwrap_or(6) as usize;
        let heads = cfg["decoder_attention_heads"].as_u64().unwrap_or(8) as usize;
        let d = cfg["d_model"].as_u64().unwrap_or(512) as usize;
        Ok(Marian {
            enc: open("encoder_model_quantized.onnx")?,
            dec: open("decoder_model_merged_quantized.onnx")?,
            tok,
            start: cfg["decoder_start_token_id"].as_i64().unwrap_or(0),
            eos: cfg["eos_token_id"].as_i64().unwrap_or(0),
            pad: cfg["pad_token_id"].as_i64().unwrap_or(0),
            layers,
            heads,
            head_dim: d / heads.max(1),
            used: Instant::now(),
        })
    }

    /// Traduit un paquet de phrases (décodage glouton avec mémoire des étapes précédentes).
    fn translate(&mut self, texts: &[String]) -> Res<Vec<String>> {
        self.used = Instant::now();
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let mut enc_ids: Vec<Vec<i64>> = Vec::new();
        for t in texts {
            let ids = self.tok.encode(t.as_str(), true).map_err(e)?.get_ids().iter().map(|x| *x as i64).collect::<Vec<_>>();
            let mut ids: Vec<i64> = ids.into_iter().take(400).collect();
            if ids.last() != Some(&self.eos) {
                ids.push(self.eos);
            }
            enc_ids.push(ids);
        }
        let b = enc_ids.len();
        let n = enc_ids.iter().map(|v| v.len()).max().unwrap_or(1);
        let mut ids = vec![self.pad; b * n];
        let mut mask = vec![0i64; b * n];
        for (i, v) in enc_ids.iter().enumerate() {
            for (j, x) in v.iter().enumerate() {
                ids[i * n + j] = *x;
                mask[i * n + j] = 1;
            }
        }
        let hidden: DynValue = {
            let mut out = self
                .enc
                .run(ort::inputs! {
                    "input_ids" => Tensor::from_array(([b, n], ids)).map_err(e)?,
                    "attention_mask" => Tensor::from_array(([b, n], mask.clone())).map_err(e)?,
                })
                .map_err(e)?;
            out.remove("last_hidden_state").ok_or("sortie de l'encodeur absente")?
        };
        // mémoire des étapes : vide au départ
        let mut past: HashMap<String, DynValue> = HashMap::new();
        for l in 0..self.layers {
            for kind in ["decoder", "encoder"] {
                for kv in ["key", "value"] {
                    let len = if kind == "decoder" { 0 } else { 1 };
                    let t = Tensor::<f32>::from_array(([b, self.heads, len, self.head_dim], vec![0f32; b * self.heads * len * self.head_dim])).map_err(e)?;
                    past.insert(format!("past_key_values.{l}.{kind}.{kv}"), t.into_dyn());
                }
            }
        }
        let max_new = (n * 2 + 16).min(256);
        let mut out: Vec<Vec<u32>> = vec![Vec::new(); b];
        let mut done = vec![false; b];
        let mut cur: Vec<i64> = vec![self.start; b];
        let mut first = true;
        for _ in 0..max_new {
            let mut inputs: Vec<(Cow<str>, SessionInputValue)> = Vec::with_capacity(4 + past.len());
            inputs.push(("encoder_attention_mask".into(), Tensor::from_array(([b, n], mask.clone())).map_err(e)?.into()));
            inputs.push(("input_ids".into(), Tensor::from_array(([b, 1usize], cur.clone())).map_err(e)?.into()));
            inputs.push(("encoder_hidden_states".into(), SessionInputValue::from(hidden.view())));
            inputs.push(("use_cache_branch".into(), Tensor::from_array(([1usize], vec![!first])).map_err(e)?.into()));
            for (k, v) in past.iter() {
                inputs.push((Cow::Owned(k.clone()), SessionInputValue::from(v.view())));
            }
            let mut res: SessionOutputs = self.dec.run(inputs).map_err(e)?;
            // mot suivant de chaque phrase
            let next: Vec<i64> = {
                let (shape, logits) = res["logits"].try_extract_tensor::<f32>().map_err(e)?;
                let v = shape[2] as usize;
                let steps = shape[1] as usize;
                (0..b)
                    .map(|i| {
                        let row = &logits[(i * steps + steps - 1) * v..(i * steps + steps) * v];
                        let mut best = 0usize;
                        let mut bv = f32::MIN;
                        for (k, x) in row.iter().enumerate() {
                            if (k as i64) != self.pad && *x > bv {
                                bv = *x;
                                best = k;
                            }
                        }
                        best as i64
                    })
                    .collect()
            };
            let names: Vec<String> = res.keys().filter(|k| k.starts_with("present.")).map(|k| k.to_string()).collect();
            for name in names {
                // la mémoire de l'encodeur ne change plus après la première étape
                if first || name.contains(".decoder.") {
                    if let Some(v) = res.remove(&name) {
                        past.insert(name.replacen("present", "past_key_values", 1), v);
                    }
                }
            }
            drop(res);
            for i in 0..b {
                if done[i] {
                    cur[i] = self.pad;
                    continue;
                }
                let t = next[i];
                let o = &mut out[i];
                if t == self.eos {
                    done[i] = true;
                    cur[i] = self.pad;
                    continue;
                }
                o.push(t as u32);
                cur[i] = t;
                // garde-fou : un même bout (1 à 4 mots) répété en boucle (« ,A ,A ,A … ») : on en garde deux
                let n = o.len();
                if let Some(p) = (1..=4usize).find(|p| n >= 5 * p && (0..4 * p).all(|k| o[n - 1 - k] == o[n - 1 - k - p])) {
                    o.truncate(n - 3 * p);
                    done[i] = true;
                    cur[i] = self.pad;
                }
            }
            first = false;
            if done.iter().all(|d| *d) {
                break;
            }
        }
        out.iter().map(|o| self.tok.decode(o, true).map(|s| s.trim().to_string()).map_err(e)).collect()
    }
}

// ------------------------------------------------------------------ langues

/// Langue d'un texte : "en", "ko", "ja", "zh", "fr" ou "mul" (autre).
fn detect(text: &str) -> &'static str {
    let (mut hangul, mut kana, mut han, mut latin) = (0, 0, 0, 0);
    for c in text.chars() {
        match c as u32 {
            0xAC00..=0xD7A3 | 0x1100..=0x11FF | 0x3130..=0x318F => hangul += 1,
            0x3040..=0x30FF => kana += 1,
            0x4E00..=0x9FFF | 0x3400..=0x4DBF => han += 1,
            _ if c.is_ascii_alphabetic() => latin += 1,
            _ => {}
        }
    }
    if hangul > 0 && hangul >= kana {
        return "ko";
    }
    if kana > 0 {
        return "ja";
    }
    if han > 0 && han * 2 >= latin {
        return "zh";
    }
    match whatlang::detect(text) {
        Some(info) if info.is_reliable() || text.split_whitespace().count() >= 3 => match info.lang() {
            whatlang::Lang::Eng => "en",
            whatlang::Lang::Fra => "fr",
            _ => "mul",
        },
        // phrase courte en lettres latines : l'anglais est de loin le plus probable ici
        _ if latin > 0 => "en",
        _ => "mul",
    }
}

/// Modèles à enchaîner de la langue `src` vers `tgt` ("fr", "en" ou "zh") ; vide : rien à traduire.
fn chain(src: &str, tgt: &str) -> Vec<&'static str> {
    if src == tgt {
        return vec![];
    }
    let to_en: Vec<&'static str> = match src {
        "en" => vec![],
        "ko" => vec!["ko-en"],
        "ja" => vec!["ja-en"],
        "zh" => vec!["zh-en"],
        // le français vers une autre langue passe par le modèle multilingue
        _ => vec!["mul-en"],
    };
    let from_en: Vec<&'static str> = match tgt {
        "en" => vec![],
        "zh" => vec!["en-zh"],
        _ => vec!["en-fr"],
    };
    to_en.into_iter().chain(from_en).collect()
}

/// Texte long découpé en phrases (le modèle travaille phrase par phrase).
/// Découpe en phrases : le modèle traduit mal plusieurs phrases d'un coup (il en saute une).
/// « Wait... what? » reste entier ; « Don't interfere. Let him play. » donne deux phrases.
fn split_sentences(t: &str) -> Vec<String> {
    let chars: Vec<char> = t.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        cur.push(c);
        if matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？' | '\n') {
            // ponctuation qui se suit (« ?! », « ... ») et guillemets fermants
            while i + 1 < chars.len() && matches!(chars[i + 1], '.' | '!' | '?' | '…' | '"' | '”' | '»' | ')' | '’' | '」' | '』') {
                i += 1;
                cur.push(chars[i]);
            }
            let cjk = matches!(c, '。' | '！' | '？' | '\n');
            let spaced = chars.get(i + 1).map(|n| n.is_whitespace()).unwrap_or(false);
            let next = chars[i + 1..].iter().find(|n| !n.is_whitespace());
            if next.is_some() && (cjk || (spaced && !next.map(|n| n.is_lowercase()).unwrap_or(false))) && !cur.trim().is_empty() {
                out.push(std::mem::take(&mut cur).trim().to_string());
            }
        }
        i += 1;
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

// ------------------------------------------------------------------ moteur

struct Engine {
    env: ort::environment::Environment,
    dir: PathBuf,
    threads: usize,
    models: HashMap<&'static str, Marian>,
}

impl Engine {
    fn model_dir(&self, pair: &str) -> PathBuf {
        let repo = PAIRS.iter().find(|(p, _)| *p == pair).map(|(_, r)| *r).unwrap_or(pair);
        self.dir.join(repo)
    }
    fn installed(&self, pair: &str) -> bool {
        let d = self.model_dir(pair);
        FILES.iter().all(|f| d.join(Path::new(f).file_name().unwrap()).is_file())
    }
    fn get(&mut self, pair: &'static str) -> Res<&mut Marian> {
        if !self.models.contains_key(pair) {
            if !self.installed(pair) {
                return Err(format!("modèle {pair} absent"));
            }
            let repo = PAIRS.iter().find(|(p, _)| *p == pair).map(|(_, r)| *r).unwrap_or(pair);
            if let Err(err) = verify_model(&self.model_dir(pair), repo) {
                // fichier retiré : RustNgo le retélécharge comme un modèle absent
                return Err(format!("modèle {pair} absent ({err})"));
            }
            let m = Marian::load(&self.env, &self.model_dir(pair), self.threads)?;
            self.models.insert(pair, m);
        }
        Ok(self.models.get_mut(pair).unwrap())
    }
    /// Décharge les modèles qui ne servent plus.
    fn trim(&mut self, idle: Duration) {
        self.models.retain(|_, m| m.used.elapsed() < idle);
    }

    fn translate(&mut self, src: &str, tgt: &str, texts: &[String]) -> Res<(Vec<Option<String>>, String)> {
        let mut out: Vec<Option<String>> = vec![None; texts.len()];
        // langue de chaque texte, puis un passage par langue
        let langs: Vec<&'static str> = texts.iter().map(|t| if src == "auto" || src.is_empty() { detect(t) } else { lang_code(src) }).collect();
        let mut main = HashMap::new();
        for l in &langs {
            *main.entry(*l).or_insert(0) += 1;
        }
        let top = main.iter().max_by_key(|(_, n)| **n).map(|(l, _)| l.to_string()).unwrap_or_default();
        for lang in ["en", "ko", "ja", "zh", "mul", "fr"] {
            let idx: Vec<usize> = (0..texts.len()).filter(|i| langs[*i] == lang && texts[*i].trim().chars().any(|c| c.is_alphabetic())).collect();
            if idx.is_empty() || chain(lang, tgt).is_empty() {
                continue;
            }
            // découpe en phrases, en gardant de quoi recoller
            let mut parts: Vec<String> = Vec::new();
            let mut owner: Vec<usize> = Vec::new();
            for i in &idx {
                for s in split_sentences(texts[*i].trim()) {
                    parts.push(s);
                    owner.push(*i);
                }
            }
            let sources = parts.clone();
            let mut cur = parts;
            for pair in chain(lang, tgt) {
                let m = self.get(pair)?;
                // paquets de 16 phrases de longueurs voisines : le paquet s'arrête avec sa phrase la plus longue
                let mut order: Vec<usize> = (0..cur.len()).collect();
                order.sort_by_key(|k| cur[*k].chars().count());
                let mut next = vec![String::new(); cur.len()];
                for chunk in order.chunks(16) {
                    let texts: Vec<String> = chunk.iter().map(|k| cur[*k].clone()).collect();
                    for (k, s) in chunk.iter().zip(m.translate(&texts)?) {
                        next[*k] = s;
                    }
                }
                cur = next;
            }
            if tgt == "zh" {
                cur = cur.iter().zip(&sources).map(|(t, src)| zh_punct(src, t)).collect();
            }
            let mut joined: HashMap<usize, String> = HashMap::new();
            for (k, s) in cur.into_iter().enumerate() {
                let e = joined.entry(owner[k]).or_default();
                // le chinois s'écrit sans espace entre les phrases
                if !e.is_empty() && tgt != "zh" {
                    e.push(' ');
                }
                e.push_str(&s);
            }
            for (i, s) in joined {
                out[i] = Some(s);
            }
        }
        Ok((out, top))
    }
}

/// Ponctuation chinoise d'une phrase traduite : le modèle anglais → chinois sépare souvent les
/// propositions par une espace et oublie le point final (« 更令人不安的是 我们落入了陷阱 »).
fn zh_punct(src: &str, t: &str) -> String {
    let cjk = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c) || ('\u{3400}'..='\u{4dbf}').contains(&c);
    let chars: Vec<char> = t.trim().chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        match c {
            ' ' if i > 0 && i + 1 < chars.len() && cjk(chars[i - 1]) && cjk(chars[i + 1]) => out.push('，'),
            ',' => out.push('，'),
            '!' => out.push('！'),
            '?' => out.push('？'),
            ':' => out.push('：'),
            ';' => out.push('；'),
            _ => out.push(*c),
        }
    }
    let out = out.trim_end_matches('.').trim_end().to_string();
    if out.ends_with(['。', '！', '？', '…', '”', '」', '）']) || out.is_empty() {
        return out;
    }
    let s = src.trim_end();
    let end = if s.ends_with('?') { "？" } else if s.ends_with('!') { "！" } else if s.ends_with("...") || s.ends_with('…') { "……" } else { "。" };
    out + end
}

fn lang_code(s: &str) -> &'static str {
    match s.split(['-', '_']).next().unwrap_or("") {
        "en" | "eng" => "en",
        "ko" | "kor" => "ko",
        "ja" | "jpn" => "ja",
        "zh" | "cmn" | "zho" => "zh",
        "fr" | "fra" => "fr",
        _ => "mul",
    }
}

// ------------------------------------------------------------------ téléchargement des modèles

#[cfg(windows)]
fn download(url: &str, dest: &Path, mut progress: impl FnMut(u64, u64)) -> Res<()> {
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinInet::*;
    struct H(*mut core::ffi::c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = InternetCloseHandle(self.0);
                }
            }
        }
    }
    let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    unsafe {
        let agent = w("RustNgo-Traducteur/0.1");
        let s = H(InternetOpenW(PCWSTR(agent.as_ptr()), INTERNET_OPEN_TYPE_PRECONFIG.0, PCWSTR::null(), PCWSTR::null(), 0));
        if s.0.is_null() {
            return Err("connexion impossible".into());
        }
        let u = w(url);
        let r = H(InternetOpenUrlW(s.0, PCWSTR(u.as_ptr()), None, INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_COOKIES | INTERNET_FLAG_NO_UI, None));
        if r.0.is_null() {
            return Err("serveur injoignable".into());
        }
        let mut status: u32 = 0;
        let mut len: u32 = 4;
        let _ = HttpQueryInfoW(r.0, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, Some(&mut status as *mut u32 as *mut _), &mut len, None);
        if status != 200 {
            return Err(format!("téléchargement refusé (code {status})"));
        }
        let mut total: u32 = 0;
        let mut tl: u32 = 4;
        let _ = HttpQueryInfoW(r.0, HTTP_QUERY_CONTENT_LENGTH | HTTP_QUERY_FLAG_NUMBER, Some(&mut total as *mut u32 as *mut _), &mut tl, None);
        let tmp = dest.with_extension("part");
        let mut f = std::fs::File::create(&tmp).map_err(e)?;
        let mut buf = vec![0u8; 256 * 1024];
        let mut got: u64 = 0;
        loop {
            let mut read: u32 = 0;
            if InternetReadFile(r.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut read).is_err() {
                return Err("téléchargement interrompu".into());
            }
            if read == 0 {
                break;
            }
            f.write_all(&buf[..read as usize]).map_err(e)?;
            got += read as u64;
            progress(got, total as u64);
        }
        drop(f);
        std::fs::rename(&tmp, dest).map_err(e)?;
        Ok(())
    }
}

#[cfg(not(windows))]
fn download(url: &str, dest: &Path, mut progress: impl FnMut(u64, u64)) -> Res<()> {
    let st = std::process::Command::new("curl").args(["-sL", "-o"]).arg(dest).arg(url).status().map_err(e)?;
    progress(1, 1);
    if st.success() {
        Ok(())
    } else {
        Err("téléchargement impossible".into())
    }
}

// ------------------------------------------------------------------ boucle principale

fn send(v: Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

fn base_dir() -> PathBuf {
    if let Some(d) = std::env::args().skip_while(|a| a != "--models").nth(1) {
        return PathBuf::from(d);
    }
    let local = std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
    local.join("RustNgo").join("traducteur")
}

fn runtime_path() -> PathBuf {
    if let Some(d) = std::env::args().skip_while(|a| a != "--runtime").nth(1) {
        return PathBuf::from(d);
    }
    let exe = std::env::current_exe().unwrap_or_default();
    exe.parent().unwrap_or(Path::new(".")).join(if cfg!(windows) { "onnxruntime.dll" } else { "libonnxruntime.so" })
}

fn main() {
    #[cfg(windows)]
    unsafe {
        // priorité basse : la navigation passe toujours avant
        use windows::Win32::System::Threading::{GetCurrentProcess, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS};
        let _ = SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
    }
    let dir = base_dir();
    let _ = std::fs::create_dir_all(&dir);
    let env = match ort::init_from(runtime_path()).map_err(e).and_then(|b| b.with_name("rustngo-traducteur").build().map_err(e)) {
        Ok(env) => env,
        Err(err) => {
            send(json!({"id": 0, "ok": false, "error": format!("moteur ONNX introuvable : {err}")}));
            return;
        }
    };
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    let threads = (cores / 2).clamp(1, 4);
    let mut engine = Engine { env, dir, threads, models: HashMap::new() };
    send(json!({"id": 0, "ok": true, "ready": true, "threads": threads}));

    // lecture des demandes dans un fil : la boucle peut ainsi décharger les modèles pendant l'attente
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            match line {
                Ok(l) => {
                    if tx.send(l).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    let mut last = Instant::now();
    loop {
        let line = match rx.recv_timeout(Duration::from_secs(20)) {
            Ok(l) => l,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                engine.trim(Duration::from_secs(180));
                if last.elapsed() > Duration::from_secs(900) {
                    return; // RustNgo le relancera au besoin
                }
                continue;
            }
            Err(_) => return,
        };
        last = Instant::now();
        let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
        let id = m["id"].clone();
        match m["op"].as_str().unwrap_or("") {
            "translate" => {
                let texts: Vec<String> = m["texts"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
                let t0 = Instant::now();
                let tgt = match m["tgt"].as_str().unwrap_or("fr") {
                    "en" => "en",
                    "zh" => "zh",
                    _ => "fr",
                };
                match engine.translate(m["src"].as_str().unwrap_or("auto"), tgt, &texts) {
                    Ok((out, src)) => send(json!({"id": id, "ok": true, "out": out, "src": src, "tgt": tgt, "ms": t0.elapsed().as_millis() as u64})),
                    Err(err) => send(json!({"id": id, "ok": false, "error": err})),
                }
            }
            "status" => {
                let have: HashMap<&str, bool> = PAIRS.iter().map(|(p, _)| (*p, engine.installed(p))).collect();
                let loaded: Vec<&str> = engine.models.keys().copied().collect();
                send(json!({"id": id, "ok": true, "models": have, "loaded": loaded, "threads": engine.threads}));
            }
            "download" => {
                let want: Vec<String> = m["models"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                let mut result = Ok(());
                'all: for pair in want {
                    let Some((_, repo)) = PAIRS.iter().find(|(p, _)| *p == pair) else { continue };
                    let d = engine.dir.join(repo);
                    let _ = std::fs::create_dir_all(&d);
                    for f in FILES {
                        let dest = d.join(Path::new(f).file_name().unwrap());
                        if dest.is_file() {
                            continue;
                        }
                        let (rev, sum) = PINNED
                            .iter()
                            .find(|(r, _, _)| r == repo)
                            .map(|(_, rev, sums)| (*rev, sums[FILES.iter().position(|x| x == f).unwrap_or(0)]))
                            .unwrap_or(("main", ""));
                        let url = format!("{REPO}/{repo}/resolve/{rev}/{f}");
                        let mut last_pct = -1i64;
                        let r = download(&url, &dest, |got, total| {
                            if total > 0 {
                                let pct = (got * 100 / total) as i64;
                                if pct / 5 != last_pct / 5 {
                                    last_pct = pct;
                                    send(json!({"id": id, "progress": pct, "model": pair, "file": f}));
                                }
                            }
                        });
                        if let Err(err) = r {
                            result = Err(err);
                            break 'all;
                        }
                        if !sum.is_empty() && sha256_file(&dest).as_deref() != Some(sum) {
                            let _ = std::fs::remove_file(&dest);
                            result = Err(format!("{f} : fichier reçu différent de l'original (empreinte SHA-256), refusé"));
                            break 'all;
                        }
                    }
                }
                match result {
                    Ok(()) => send(json!({"id": id, "ok": true})),
                    Err(err) => send(json!({"id": id, "ok": false, "error": err})),
                }
            }
            "bench" => {
                let sample: Vec<String> = [
                    "They're no different from beasts.",
                    "Sorry to keep you waiting!",
                    "If they can't bark loud enough, they'll be looked down on.",
                    "Why are swordsmen always so loud?",
                    "Just accept it.",
                    "I remember this wound well.",
                    "We have to get out of here before they come back.",
                    "What are you talking about?",
                ]
                .iter()
                .map(|s| s.to_string())
                .collect();
                let t0 = Instant::now();
                let warm = engine.translate("en", "fr", &sample[..1]);
                let load_ms = t0.elapsed().as_millis() as u64;
                let t1 = Instant::now();
                let r = engine.translate("en", "fr", &sample);
                let ms = t1.elapsed().as_millis() as u64;
                match (warm, r) {
                    (Ok(_), Ok((out, _))) => send(json!({"id": id, "ok": true, "load_ms": load_ms, "ms_8": ms, "sample": out})),
                    (Err(err), _) | (_, Err(err)) => send(json!({"id": id, "ok": false, "error": err})),
                }
            }
            "quit" => return,
            _ => send(json!({"id": id, "ok": false, "error": "demande inconnue"})),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn langues() {
        assert_eq!(detect("사형, 어디 가세요?"), "ko");
        assert_eq!(detect("ちょっと待って！"), "ja");
        assert_eq!(detect("我们必须离开这里。"), "zh");
        assert_eq!(detect("Sorry to keep you waiting!"), "en");
        assert_eq!(detect("Ok"), "en");
        assert_eq!(detect("Je ne sais pas ce que tu veux dire par là."), "fr");
        assert_eq!(chain("ko", "fr"), vec!["ko-en", "en-fr"]);
        assert_eq!(chain("ko", "en"), vec!["ko-en"]);
        assert_eq!(chain("ja", "zh"), vec!["ja-en", "en-zh"]);
        assert_eq!(chain("en", "zh"), vec!["en-zh"]);
        assert!(chain("en", "en").is_empty() && chain("zh", "zh").is_empty() && chain("fr", "fr").is_empty());
        assert_eq!(chain("fr", "en"), vec!["mul-en"]);
        assert_eq!(zh_punct("The more disturbing thing is that we fell into the trap.", "更令人不安的是 我们落入了陷阱"), "更令人不安的是，我们落入了陷阱。");
        assert_eq!(zh_punct("Sorry to keep you waiting!", "抱歉让你久等了!"), "抱歉让你久等了！");
        assert_eq!(zh_punct("What?", "什么"), "什么？");
    }
    #[test]
    fn phrases() {
        let long = "This is the first sentence of a long paragraph. ".repeat(10);
        assert!(split_sentences(&long).len() >= 9);
        assert_eq!(split_sentences("Short."), vec!["Short.".to_string()]);
        assert_eq!(split_sentences("Don't interfere. Let him play!"), vec!["Don't interfere.", "Let him play!"]);
        assert_eq!(split_sentences("Wait... what? \"No way!\" Huh..."), vec!["Wait... what?", "\"No way!\"", "Huh..."]);
        assert_eq!(split_sentences("이제 시작이다. 준비됐나?"), vec!["이제 시작이다.", "준비됐나?"]);
        assert_eq!(split_sentences("行くぞ。準備はいいか？"), vec!["行くぞ。", "準備はいいか？"]);
    }
}
