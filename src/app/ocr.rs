//! Traduction de scans, côté Windows : téléchargement de l'image, décodage, lecture du texte
//! (OCR intégré à Windows, sur le PC), puis traduction et adaptation (module `scans`).
//! Tout tourne dans un fil de travail à part : une image à la fois, dans l'ordre de lecture,
//! pour que la mémoire de la série suive l'histoire.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

use rustngo::scans::{self, Lang, Line, Memory};
use serde_json::{json, Value};
#[cfg(windows)]
use windows::core::{Interface, HSTRING};
#[cfg(windows)]
use windows::Globalization::Language;
#[cfg(windows)]
use windows::Graphics::Imaging::*;
#[cfg(windows)]
use windows::Media::Ocr::OcrEngine;
#[cfg(windows)]
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
#[cfg(windows)]
use windows_future::IAsyncOperation;

/// Linux : le texte des images est lu par Tesseract (programme libre, installé avec les
/// langues voulues : `tesseract-ocr-kor`, `-jpn`, `-chi-sim`…). Une lecture = un appel du
/// programme sur une bande de l'image, envoyée en niveaux de gris sur son entrée standard.
#[cfg(not(windows))]
#[derive(Clone)]
pub struct OcrEngine {
    /// langues Tesseract (« kor », « jpn+jpn_vert »…)
    lang: String,
    /// mots collés (japonais, chinois) ou séparés par des espaces
    spaced: bool,
}

#[cfg(not(windows))]
pub fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    let (w, h, px) = sys::decode_bgra(bytes).ok_or("format d'image non pris en charge")?;
    if w < 16 || h < 16 || w * h > 60_000_000 {
        return Err(format!("taille d'image inattendue ({w}×{h})"));
    }
    Ok(Decoded { w, h, px })
}

/// Langues que Tesseract sait lire sur ce PC (gardées 20 s : la liste change seulement après une installation).
#[cfg(not(windows))]
fn tesseract_langs() -> Vec<String> {
    static CACHE: Mutex<Option<(std::time::Instant, Vec<String>)>> = Mutex::new(None);
    if let Ok(c) = CACHE.lock() {
        if let Some((t, v)) = c.as_ref() {
            if t.elapsed() < std::time::Duration::from_secs(20) {
                return v.clone();
            }
        }
    }
    let v: Vec<String> = std::process::Command::new("tesseract")
        .arg("--list-langs")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().skip(1).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default();
    if let Ok(mut c) = CACHE.lock() {
        *c = Some((std::time::Instant::now(), v.clone()));
    }
    v
}

#[cfg(not(windows))]
pub fn engine_for(lang: Lang) -> Option<OcrEngine> {
    let have = tesseract_langs();
    let (want, spaced): (&[&str], bool) = match lang {
        Lang::Ko => (&["kor"], true),
        Lang::Ja => (&["jpn", "jpn_vert"], false),
        Lang::Zh => (&["chi_sim", "chi_tra"], false),
        Lang::En => (&["eng"], true),
    };
    let found: Vec<&str> = want.iter().copied().filter(|w| have.iter().any(|h| h == w)).collect();
    if found.is_empty() {
        return None;
    }
    Some(OcrEngine { lang: found.join("+"), spaced })
}

#[cfg(not(windows))]
pub fn available() -> Vec<Lang> {
    Lang::ALL.iter().copied().filter(|l| engine_for(*l).is_some()).collect()
}

/// Paquets à installer (Debian, Ubuntu, Mint) pour lire ces langues.
#[cfg(not(windows))]
pub fn install_hint(langs: &[Lang]) -> String {
    let mut pk = vec!["tesseract-ocr".to_string()];
    for l in langs {
        pk.push(match l {
            Lang::Ko => "tesseract-ocr-kor",
            Lang::Ja => "tesseract-ocr-jpn",
            Lang::Zh => "tesseract-ocr-chi-sim",
            Lang::En => "tesseract-ocr-eng",
        }.to_string());
    }
    format!("sudo apt install {}", pk.join(" "))
}

/// Pas d'installation depuis RustNgo sous Linux (il faut les droits administrateur) : la page
/// montre la commande à lancer.
#[cfg(not(windows))]
pub fn install(_langs: &[Lang]) -> bool {
    false
}

#[cfg(not(windows))]
pub fn max_dim() -> usize {
    2600
}

/// Lit un tampon BGRA avec Tesseract : lignes et rectangles (x0, y0, x1, y1) en pixels du tampon.
#[cfg(not(windows))]
fn ocr_pixels(engine: &OcrEngine, px: &[u8], w: usize, h: usize) -> Result<Vec<(String, f32, f32, f32, f32)>, String> {
    use std::io::Write;
    // image PGM (niveaux de gris) : simple à produire, lue directement par Tesseract
    let mut pgm = format!("P5\n{w} {h}\n255\n").into_bytes();
    pgm.reserve(w * h);
    for p in px.chunks_exact(4).take(w * h) {
        pgm.push(((p[2] as u32 * 299 + p[1] as u32 * 587 + p[0] as u32 * 114) / 1000) as u8);
    }
    let mut child = std::process::Command::new("tesseract")
        .args(["stdin", "stdout", "-l", &engine.lang, "--psm", "11", "tsv"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|_| "Tesseract introuvable".to_string())?;
    if let Some(mut si) = child.stdin.take() {
        let _ = si.write_all(&pgm);
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let tsv = String::from_utf8_lossy(&out.stdout);
    // level page_num block_num par_num line_num word_num left top width height conf text
    let mut lines: Vec<((u32, u32, u32), String, f32, f32, f32, f32)> = Vec::new();
    for row in tsv.lines().skip(1) {
        let c: Vec<&str> = row.split('\t').collect();
        if c.len() < 12 || c[0] != "5" {
            continue;
        }
        let text = c[11].trim();
        let conf: f32 = c[10].parse().unwrap_or(-1.0);
        if text.is_empty() || conf < 25.0 {
            continue;
        }
        let n = |i: usize| c[i].parse::<f32>().unwrap_or(0.0);
        let key = (c[2].parse().unwrap_or(0), c[3].parse().unwrap_or(0), c[4].parse().unwrap_or(0));
        let (x0, y0, x1, y1) = (n(6), n(7), n(6) + n(8), n(7) + n(9));
        match lines.iter_mut().find(|l| l.0 == key) {
            Some(l) => {
                // Tesseract coupe parfois un mot coréen syllabe par syllabe : une espace seulement
                // si l'écart entre les deux mots est net
                if engine.spaced && x0 - l.4 > (y1 - y0) * 0.3 {
                    l.1.push(' ');
                }
                l.1.push_str(text);
                l.2 = l.2.min(x0);
                l.3 = l.3.min(y0);
                l.4 = l.4.max(x1);
                l.5 = l.5.max(y1);
            }
            None => lines.push((key, text.to_string(), x0, y0, x1, y1)),
        }
    }
    Ok(lines.into_iter().map(|(_, t, a, b, c, d)| (t, a, b, c, d)).collect())
}

/// Lit le texte des bandes données.
#[cfg(not(windows))]
pub fn recognize(engine: &OcrEngine, img: &Decoded, bands: &[Band]) -> Result<Vec<Line>, String> {
    let f = read_factor(img.w, max_dim());
    let mut out = Vec::new();
    for bd in bands {
        let th = bd.y1 - bd.y0;
        if th < 8 {
            continue;
        }
        let slice = &img.px[bd.y0 * img.w * 4..bd.y1 * img.w * 4];
        let (px, tw, tth) = if (f - 1.0).abs() > 0.01 { scale(slice, img.w, th, f) } else { (slice.to_vec(), img.w, th) };
        for (text, x0, yy0, x1, yy1) in ocr_pixels(engine, &px, tw, tth)? {
            let (x, y, w, h) = (x0 / f, yy0 / f + bd.y0 as f32, (x1 - x0) / f, (yy1 - yy0) / f);
            let cy = y + h / 2.0 - bd.y0 as f32;
            if cy < bd.skip_top as f32 || cy > (th - bd.skip_bottom) as f32 {
                continue; // déjà lue par la bande voisine
            }
            out.push(Line { text, x, y, w, h });
        }
    }
    Ok(out)
}

/// Relit une zone (une bulle) agrandie de `f`.
#[cfg(not(windows))]
fn recognize_region(engine: &OcrEngine, img: &Decoded, r: [usize; 4], f: f32, mask: Option<&scans::Missed>) -> Vec<Line> {
    let (x0, y0, x1, y1) = (r[0], r[1], r[2].min(img.w), r[3].min(img.h));
    if x1 <= x0 + 8 || y1 <= y0 + 8 {
        return Vec::new();
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let crop = crop_px(img, [x0, y0, x1, y1], mask);
    let (px, tw, th) = scale(&crop, cw, ch, f);
    ocr_pixels(engine, &px, tw, th)
        .map(|v| v.into_iter().map(|(text, a, b, c, d)| Line { text, x: a / f + x0 as f32, y: b / f + y0 as f32, w: (c - a) / f, h: (d - b) / f }).collect())
        .unwrap_or_default()
}

use super::sys;

/// Image décodée : pixels BGRA.
pub struct Decoded {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

/// Morceau de l'image (x0, y0, x1, y1) ; avec une bulle, tout ce qui est hors de la bulle est blanchi
/// (contour, dessin autour) : le lecteur ne voit plus que les lettres sur le blanc.
fn crop_px(img: &Decoded, r: [usize; 4], mask: Option<&scans::Missed>) -> Vec<u8> {
    let [x0, y0, x1, y1] = r;
    let mut crop = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
    for y in y0..y1 {
        let row = &img.px[(y * img.w + x0) * 4..(y * img.w + x1) * 4];
        match mask {
            None => crop.extend_from_slice(row),
            Some(m) => {
                for (k, p) in row.chunks_exact(4).enumerate() {
                    crop.extend_from_slice(if m.covers(x0 + k, y) { p } else { &[255, 255, 255, 255] });
                }
            }
        }
    }
    crop
}

#[cfg(windows)]
pub fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    let e = |m: &'static str| move |x: windows::core::Error| format!("{m} ({})", x.message());
    let stream = InMemoryRandomAccessStream::new().map_err(e("flux"))?;
    let writer = DataWriter::CreateDataWriter(&stream).map_err(e("écriture"))?;
    writer.WriteBytes(bytes).map_err(e("écriture"))?;
    let op: IAsyncOperation<u32> = writer.StoreAsync().map_err(e("écriture"))?.cast().map_err(e("écriture"))?;
    op.join().map_err(e("écriture"))?;
    let _ = writer.DetachStream();
    stream.Seek(0).map_err(e("flux"))?;
    let dec = BitmapDecoder::CreateAsync(&stream).map_err(e("format"))?.join().map_err(e("format d'image non pris en charge"))?;
    let (w, h) = (dec.OrientedPixelWidth().map_err(e("taille"))? as usize, dec.OrientedPixelHeight().map_err(e("taille"))? as usize);
    if w < 16 || h < 16 || w * h > 60_000_000 {
        return Err(format!("taille d'image inattendue ({w}×{h})"));
    }
    let tr = BitmapTransform::new().map_err(e("décodage"))?;
    let prov = dec
        .GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, &tr, ExifOrientationMode::RespectExifOrientation, ColorManagementMode::DoNotColorManage)
        .map_err(e("décodage"))?
        .join()
        .map_err(e("décodage"))?;
    let data = prov.DetachPixelData().map_err(e("décodage"))?;
    if data.len() < w * h * 4 {
        return Err("image incomplète".into());
    }
    Ok(Decoded { w, h, px: data.to_vec() })
}

/// Lecteur de texte de Windows pour une langue (None si la langue n'est pas installée).
#[cfg(windows)]
pub fn engine(tag: &str) -> Option<OcrEngine> {
    let lang = Language::CreateLanguage(&HSTRING::from(tag)).ok()?;
    if !OcrEngine::IsLanguageSupported(&lang).ok()? {
        return None;
    }
    OcrEngine::TryCreateFromLanguage(&lang).ok()
}

#[cfg(windows)]
pub fn engine_for(lang: Lang) -> Option<OcrEngine> {
    lang.ocr_tags().iter().find_map(|t| engine(t))
}

/// Langues que Windows sait lire sur ce PC.
#[cfg(windows)]
pub fn available() -> Vec<Lang> {
    Lang::ALL.iter().copied().filter(|l| engine_for(*l).is_some()).collect()
}

/// Installe la lecture des langues manquantes (Windows demande l'accord de l'utilisateur).
#[cfg(windows)]
pub fn install(langs: &[Lang]) -> bool {
    if langs.is_empty() {
        return false;
    }
    let cmd: Vec<String> = langs.iter().map(|l| format!("Add-WindowsCapability -Online -Name '{}'", l.ocr_capability())).collect();
    let args = format!("-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command \"{}\"", cmd.join("; "));
    sys::run_elevated("powershell.exe", &args)
}

/// Agrandissement léger (bilinéaire) d'une bande de l'image : le texte des scans est parfois petit.
fn scale(src: &[u8], w: usize, h: usize, f: f32) -> (Vec<u8>, usize, usize) {
    let (nw, nh) = ((((w as f32) * f) as usize).max(1), (((h as f32) * f) as usize).max(1));
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        let sy = (y as f32 + 0.5) / f - 0.5;
        let y0 = (sy.floor().max(0.0) as usize).min(h - 1);
        let y1 = (y0 + 1).min(h - 1);
        let fy = (sy - y0 as f32).clamp(0.0, 1.0);
        for x in 0..nw {
            let sx = (x as f32 + 0.5) / f - 0.5;
            let x0 = (sx.floor().max(0.0) as usize).min(w - 1);
            let x1 = (x0 + 1).min(w - 1);
            let fx = (sx - x0 as f32).clamp(0.0, 1.0);
            for c in 0..4 {
                let p = |xx: usize, yy: usize| src[(yy * w + xx) * 4 + c] as f32;
                let v = p(x0, y0) * (1.0 - fx) * (1.0 - fy) + p(x1, y0) * fx * (1.0 - fy) + p(x0, y1) * (1.0 - fx) * fy + p(x1, y1) * fx * fy;
                out[(y * nw + x) * 4 + c] = v as u8;
            }
        }
    }
    (out, nw, nh)
}

/// Bande de l'image à lire : lignes [y0, y1), et les marges où une ligne est déjà lue par la voisine.
#[derive(Clone, Copy, Debug)]
pub struct Band {
    pub y0: usize,
    pub y1: usize,
    pub skip_top: usize,
    pub skip_bottom: usize,
}

/// Repère les zones qui contiennent quelque chose (dessin ou texte) : les grands aplats vides
/// des webtoons sont sautés, sans aucune lecture. Coût : un passage rapide sur l'image.
pub fn content_bands(img: &Decoded, band: usize) -> Vec<Band> {
    let (w, h) = (img.w, img.h);
    let lum = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        (img.px[i] as i32 * 29 + img.px[i + 1] as i32 * 150 + img.px[i + 2] as i32 * 77) >> 8
    };
    let need = (w / 3 / 250).max(2);
    let mut busy = vec![false; h];
    for y in (0..h).step_by(2) {
        let mut edges = 0;
        let mut x = 0;
        while x + 3 < w {
            if (lum(x, y) - lum(x + 3, y)).abs() > 40 {
                edges += 1;
                if edges >= need {
                    break;
                }
            }
            x += 3;
        }
        if edges >= need {
            busy[y] = true;
            if y + 1 < h {
                busy[y + 1] = true;
            }
        }
    }
    // zones occupées, rapprochées si l'écart est petit, avec une petite marge
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut y = 0;
    while y < h {
        if !busy[y] {
            y += 1;
            continue;
        }
        let s0 = y;
        while y < h && busy[y] {
            y += 1;
        }
        let (a, b) = (s0.saturating_sub(24), (y + 24).min(h));
        match runs.last_mut() {
            Some(last) if a <= last.1 + 80 => last.1 = b,
            _ => runs.push((a, b)),
        }
    }
    // découpe en bandes qui se chevauchent un peu (une ligne coupée est lue par la suivante)
    let overlap = 160usize.min(band / 3);
    let mut out = Vec::new();
    for (a, b) in runs {
        let mut y0 = a;
        loop {
            let y1 = (y0 + band).min(b);
            let last = y1 >= b;
            out.push(Band { y0, y1, skip_top: if y0 > a { overlap / 2 } else { 0 }, skip_bottom: if last { 0 } else { overlap / 2 } });
            if last {
                break;
            }
            y0 = y1 - overlap;
        }
    }
    out
}

/// Facteur de lecture : agrandir seulement les petites images, réduire les très larges.
fn read_factor(w: usize, max: usize) -> f32 {
    let f = if w < 700 {
        1.5
    } else if w > 1600 {
        1600.0 / w as f32
    } else {
        1.0
    };
    f.min(max as f32 / w as f32).max(0.3)
}

#[cfg(windows)]
pub fn max_dim() -> usize {
    OcrEngine::MaxImageDimension().unwrap_or(2600).max(800) as usize
}

/// Lit le texte des bandes données.
#[cfg(windows)]
pub fn recognize(engine: &OcrEngine, img: &Decoded, bands: &[Band]) -> Result<Vec<Line>, String> {
    let e = |m: &'static str| move |x: windows::core::Error| format!("{m} ({})", x.message());
    let f = read_factor(img.w, max_dim());
    let mut out = Vec::new();
    for bd in bands {
        let th = bd.y1 - bd.y0;
        if th < 8 {
            continue;
        }
        let slice = &img.px[bd.y0 * img.w * 4..bd.y1 * img.w * 4];
        let (px, tw, tth) = if (f - 1.0).abs() > 0.01 { scale(slice, img.w, th, f) } else { (slice.to_vec(), img.w, th) };
        for (text, x0, yy0, x1, yy1) in ocr_pixels(engine, &px, tw, tth).map_err(e("lecture"))? {
            let (x, y, w, h) = (x0 / f, yy0 / f + bd.y0 as f32, (x1 - x0) / f, (yy1 - yy0) / f);
            let cy = y + h / 2.0 - bd.y0 as f32;
            if cy < bd.skip_top as f32 || cy > (th - bd.skip_bottom) as f32 {
                continue; // déjà lue par la bande voisine
            }
            out.push(Line { text, x, y, w, h });
        }
    }
    Ok(out)
}

/// Lignes lues dans un tampon BGRA : texte et rectangle (x0, y0, x1, y1) en pixels du tampon.
#[cfg(windows)]
fn ocr_pixels(engine: &OcrEngine, px: &[u8], w: usize, h: usize) -> windows::core::Result<Vec<(String, f32, f32, f32, f32)>> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(px)?;
    let buf = writer.DetachBuffer()?;
    let sb = SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, w as i32, h as i32)?;
    let res = engine.RecognizeAsync(&sb)?.join()?;
    let lines = res.Lines()?;
    let mut out = Vec::new();
    for i in 0..lines.Size().unwrap_or(0) {
        let Ok(line) = lines.GetAt(i) else { continue };
        let text = line.Text().map(|t| t.to_string()).unwrap_or_default();
        let Ok(words) = line.Words() else { continue };
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for j in 0..words.Size().unwrap_or(0) {
            if let Ok(r) = words.GetAt(j).and_then(|w| w.BoundingRect()) {
                x0 = x0.min(r.X);
                y0 = y0.min(r.Y);
                x1 = x1.max(r.X + r.Width);
                y1 = y1.max(r.Y + r.Height);
            }
        }
        if x0 == f32::MAX || text.trim().is_empty() {
            continue;
        }
        out.push((text, x0, y0, x1, y1));
    }
    Ok(out)
}

/// Relit une zone (une bulle) agrandie de `f` : les petites lettres sont mieux lues.
#[cfg(windows)]
fn recognize_region(engine: &OcrEngine, img: &Decoded, r: [usize; 4], f: f32, mask: Option<&scans::Missed>) -> Vec<Line> {
    let (x0, y0, x1, y1) = (r[0], r[1], r[2].min(img.w), r[3].min(img.h));
    if x1 <= x0 + 8 || y1 <= y0 + 8 {
        return Vec::new();
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let crop = crop_px(img, [x0, y0, x1, y1], mask);
    let (px, tw, th) = scale(&crop, cw, ch, f);
    ocr_pixels(engine, &px, tw, th)
        .map(|v| v.into_iter().map(|(text, a, b, c, d)| Line { text, x: a / f + x0 as f32, y: b / f + y0 as f32, w: (c - a) / f, h: (d - b) / f }).collect())
        .unwrap_or_default()
}

/// Images déjà reçues par les onglets (la page les a chargées : inutile de les retélécharger).
#[derive(Default)]
pub struct ImageCache {
    items: std::collections::VecDeque<(String, Arc<Vec<u8>>)>,
    total: usize,
}

impl ImageCache {
    pub fn put(&mut self, url: String, bytes: Vec<u8>) {
        if self.items.iter().any(|(u, _)| *u == url) {
            return;
        }
        self.total += bytes.len();
        self.items.push_back((url, Arc::new(bytes)));
        // 64 Mo au plus en mémoire (une quarantaine de pages de manhwa)
        while self.total > 64 * 1024 * 1024 {
            match self.items.pop_front() {
                Some((_, b)) => self.total -= b.len(),
                None => break,
            }
        }
    }
    pub fn get(&self, url: &str) -> Option<Arc<Vec<u8>>> {
        if let Some((_, b)) = self.items.iter().rev().find(|(u, _)| u == url) {
            return Some(b.clone());
        }
        // même image avec une autre fin d'adresse (paramètres, encodage)
        let base = |u: &str| u.split(['?', '#']).next().unwrap_or(u).replace("%20", " ").to_ascii_lowercase();
        let want = base(url);
        self.items.iter().rev().find(|(u, _)| base(u) == want).map(|(_, b)| b.clone())
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    /// Plus aucun onglet ne traduit : la mémoire revient au système.
    pub fn clear(&mut self) {
        self.items.clear();
        self.items.shrink_to_fit();
        self.total = 0;
    }
}

/// Temps passé sur une image (journal).
#[derive(Default)]
struct Timing {
    /// image AVIF que Windows ne lit pas : renvoyée à l'onglet, qui la décode lui-même
    avif: Option<Vec<u8>>,
    /// traduction pas encore prête : l'onglet envoie l'image qu'il a déjà
    need: bool,
    image: u128,
    from_page: bool,
    read: u128,
    reread: usize,
    translate: u128,
}

// ------------------------------------------------------------------ fil de travail

pub struct Job {
    pub tab: u32,
    pub rid: u64,
    pub url: String,
    pub referer: String,
    /// image fournie par la page (déjà lisible par elle), sinon téléchargée ici
    pub data: Option<Vec<u8>>,
    pub lang: Option<Lang>,
    pub series: String,
    /// zone entourée à la main (x, y, largeur, hauteur en pixels de l'image) : bulle oubliée
    pub zone: Option<[f32; 4]>,
    /// onglet privé : rien n'est écrit sur le disque (ni cache, ni pages gardées, ni mémoire des phrases)
    pub private: bool,
    /// la page sait relire l'image elle-même : si la traduction n'est pas déjà prête, on la lui demande
    /// plutôt que de la retélécharger
    pub ask: bool,
}

/// Adresse d'image acceptable : web public seulement (jamais le PC lui-même ni le réseau local).
pub fn public_url(url: &str) -> bool {
    rustngo::util::public_url(url)
}

fn fnv(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Partagé entre les fils de travail.
struct Shared {
    memory: Arc<Mutex<Memory>>,
    tab_lang: Mutex<HashMap<u32, Lang>>,
    /// bulles déjà traduites pendant la session (« Quoi ?! », « Attends ! »…)
    phrases: Mutex<HashMap<(Lang, String), String>>,
    /// nouvelles phrases pas encore écrites sur le disque, et dernier enregistrement
    phrases_new: Mutex<(usize, std::time::Instant)>,
    cache: PathBuf,
    /// pages gardées pour améliorer la traduction (image + lecture + résultat)
    study: PathBuf,
    images: Arc<Mutex<ImageCache>>,
    /// Google a demandé de ralentir (code 429) : pas de nouvelle demande avant cet instant
    google_pause: Mutex<Option<std::time::Instant>>,
    log: Arc<dyn Fn(String) + Send + Sync>,
    /// textes déjà traduits (langue détectée) : traduction brute et langue
    auto: Mutex<HashMap<String, (String, String)>>,
    /// premier service de Google en refus (code 429) : on passe directement par le second jusqu'à cet instant
    gtx_off: Mutex<Option<std::time::Instant>>,
    /// traducteur local (sur le PC, sans limite)
    local: Arc<super::local::Local>,
    /// noms de site des filigranes déjà vus (« rokaricomics ») : leurs morceaux coupés ne sont pas traduits
    marks: Mutex<Vec<String>>,
}

impl Shared {
    fn gtx_ok(&self) -> bool {
        self.gtx_off.lock().map(|p| p.map(|t| std::time::Instant::now() >= t).unwrap_or(true)).unwrap_or(true)
    }
    /// Le premier service refuse : on le laisse tranquille 30 minutes (insister prolonge le blocage).
    fn gtx_refused(&self, code: u16) {
        if let Ok(mut p) = self.gtx_off.lock() {
            if p.map(|t| std::time::Instant::now() >= t).unwrap_or(true) {
                (self.log)(format!("traduction : premier service de Google en refus (code {code}), second service utilisé pendant 30 min"));
            }
            *p = Some(std::time::Instant::now() + std::time::Duration::from_secs(1800));
        }
    }
}

impl Shared {
    fn phrases_file(&self) -> PathBuf {
        self.cache.with_file_name("scans-phrases-2.json")
    }
    fn load_phrases(&self) {
        let Ok(t) = std::fs::read_to_string(self.phrases_file()) else { return };
        let Ok(list) = serde_json::from_str::<Vec<(String, String, String)>>(&t) else { return };
        if let Ok(mut m) = self.phrases.lock() {
            for (l, k, fr) in list {
                if let Some(l) = Lang::from_code(&l) {
                    m.insert((l, k), fr);
                }
            }
        }
    }
    /// Écrit les traductions sur le disque (au plus toutes les 20 s, ou dès 40 nouvelles).
    fn save_phrases(&self, force: bool) {
        let Ok(mut st) = self.phrases_new.lock() else { return };
        if st.0 == 0 || (!force && st.0 < 40 && st.1.elapsed().as_secs() < 20) {
            return;
        }
        let list: Vec<(String, String, String)> = match self.phrases.lock() {
            Ok(m) => m.iter().map(|((l, k), fr)| (l.code().to_string(), k.clone(), fr.clone())).collect(),
            Err(_) => return,
        };
        let tmp = self.phrases_file().with_extension("tmp");
        if std::fs::write(&tmp, serde_json::to_string(&list).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, self.phrases_file());
        }
        *st = (0, std::time::Instant::now());
    }
    fn study_on(&self) -> bool {
        self.memory.lock().map(|m| !m.etude_off).unwrap_or(false)
    }
    /// Garde la page : image d'origine, lignes lues par Windows et résultat, rangées par série.
    fn keep_page(&self, job: &Job, bytes: &[u8], lines: &[Line], result: &Value) {
        let folder: String = job.series.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(80).collect();
        let dir = self.study.join(if folder.is_empty() { "divers".to_string() } else { folder });
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let ext = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
            "png"
        } else if bytes.len() > 12 && &bytes[8..12] == b"WEBP" {
            "webp"
        } else if bytes.starts_with(b"GIF") {
            "gif"
        } else {
            "jpg"
        };
        let name = format!("{:016x}", fnv(if job.data.is_some() { bytes } else { job.url.as_bytes() }));
        let _ = std::fs::write(dir.join(format!("{name}.{ext}")), bytes);
        let info = json!({"url": job.url, "page": job.referer, "series": job.series, "image": format!("{name}.{ext}"),
            "version": env!("CARGO_PKG_VERSION"), "lines": lines, "result": result});
        let _ = std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string_pretty(&info).unwrap_or_default());
        prune_study(&self.study);
    }
}

/// Le dossier d'étude reste sous 1 500 pages environ (les plus anciennes partent).
fn prune_study(dir: &std::path::Path) {
    // au plus une fois toutes les 10 minutes : parcourir des milliers de fichiers à chaque page coûte pour rien
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if now < LAST.load(std::sync::atomic::Ordering::Relaxed) + 600 {
        return;
    }
    LAST.store(now, std::sync::atomic::Ordering::Relaxed);
    // 300 Mo et 3 000 fichiers au plus : les pages les plus anciennes laissent la place
    let mut files: Vec<(std::time::SystemTime, PathBuf, u64)> = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for sub in rd.flatten() {
        if let Ok(rd2) = std::fs::read_dir(sub.path()) {
            files.extend(rd2.flatten().filter_map(|e| {
                let m = e.metadata().ok()?;
                Some((m.modified().ok()?, e.path(), m.len()))
            }));
        }
    }
    let mut total: u64 = files.iter().map(|f| f.2).sum();
    let mut count = files.len();
    if total <= 300 * 1024 * 1024 && count <= 3000 {
        return;
    }
    files.sort();
    for (_, p, len) in &files {
        if total <= 250 * 1024 * 1024 && count <= 2600 {
            break;
        }
        if std::fs::remove_file(p).is_ok() {
            total = total.saturating_sub(*len);
            count -= 1;
        }
    }
}

/// Démarre la traduction des scans : jusqu'à deux lectures en parallèle, en priorité basse
/// (la navigation reste fluide). `reply(onglet, json)` renvoie le résultat ; `log` écrit au journal.
/// Traduction de textes (page, sous-titres) : pas de lecture d'image, un fil à part pour ne pas attendre les scans.
pub enum TextWork {
    Texts { texts: Vec<String>, spoken: bool },
    File(String),
}

pub struct TextJob {
    pub tab: u32,
    pub rid: u64,
    /// canal de réponse : "scans" (barre 文A) ou "tr" (sous-titres)
    pub channel: &'static str,
    pub work: TextWork,
}

pub struct Workers {
    pub img: Sender<Job>,
    pub text: Sender<TextJob>,
}

pub fn start(memory: Arc<Mutex<Memory>>, cache: PathBuf, images: Arc<Mutex<ImageCache>>, mode: Arc<std::sync::atomic::AtomicU8>, reply: impl Fn(u32, String) + Send + Sync + 'static, log: impl Fn(String) + Send + Sync + 'static) -> Workers {
    let (tx, rx) = channel::<Job>();
    let rx = Arc::new(Mutex::new(rx));
    let _ = std::fs::create_dir_all(&cache);
    prune_cache(&cache);
    let study = cache.with_file_name("scans-etude");
    let log: Arc<dyn Fn(String) + Send + Sync> = Arc::new(log);
    let shared = Arc::new(Shared {
        memory,
        tab_lang: Mutex::new(HashMap::new()),
        phrases: Mutex::new(HashMap::new()),
        phrases_new: Mutex::new((0, std::time::Instant::now())),
        cache,
        study,
        images,
        google_pause: Mutex::new(None),
        log: log.clone(),
        auto: Mutex::new(HashMap::new()),
        gtx_off: Mutex::new(None),
        local: Arc::new(super::local::Local::new(mode, log.clone())),
        marks: Mutex::new(Vec::new()),
    });
    shared.local.warm();
    shared.load_phrases();
    let reply = Arc::new(reply);
    // fil des textes
    let (ttx, trx) = channel::<TextJob>();
    {
        let (shared, reply) = (shared.clone(), reply.clone());
        let _ = std::thread::Builder::new().name("textes".into()).spawn(move || {
            #[cfg(windows)]
            unsafe {
                use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            }
            while let Ok(job) = trx.recv() {
                let t0 = std::time::Instant::now();
                // une erreur imprévue sur un texte ne coupe pas la traduction des suivants
                let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &job.work {
                    TextWork::Texts { texts, spoken } => {
                        let (out, lang) = translate_auto(&shared, texts, *spoken);
                        json!({"ok": true, "out": out, "lang": lang})
                    }
                    TextWork::File(text) => match rustngo::translate::SubFile::parse(text) {
                        Some(f) => {
                            let texts = f.texts();
                            let (out, lang) = translate_auto(&shared, &texts, true);
                            let done = out.iter().filter(|o| o.is_some()).count();
                            (shared.log)(format!("sous-titres : fichier {:?}, {} réplique(s), {} traduite(s) depuis « {} », {} ms", f.fmt(), texts.len(), done, lang, t0.elapsed().as_millis()));
                            if rustngo::translate::is_target(&lang) || done == 0 {
                                json!({"ok": false, "error": "déjà en français ou traduction indisponible"})
                            } else {
                                json!({"ok": true, "text": f.rebuild(&out)})
                            }
                        }
                        None => json!({"ok": false, "error": "format de sous-titres inconnu"}),
                    },
                }));
                let mut msg = run.unwrap_or_else(|_| json!({"ok": false, "error": "erreur interne (notée dans le journal)"}));
                msg["id"] = json!(job.rid);
                msg["rng"] = json!(job.channel);
                reply(job.tab, msg.to_string());
                shared.save_phrases(false);
            }
        });
    }
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).min(4) / 2;
    for k in 0..workers.max(1) {
        let (rx, shared, reply, log) = (rx.clone(), shared.clone(), reply.clone(), log.clone());
        let _ = std::thread::Builder::new().name(format!("scans-{k}")).spawn(move || {
            #[cfg(windows)]
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            }
            let mut engines: HashMap<Lang, Option<OcrEngine>> = HashMap::new();
            loop {
                let job = match rx.lock() {
                    Ok(r) => match r.recv() {
                        Ok(j) => j,
                        Err(_) => break,
                    },
                    Err(_) => break,
                };
                let t0 = std::time::Instant::now();
                let mut tm = Timing::default();
                VIA.with(|v| v.set(0));
                // une image qui fait échouer la lecture n'arrête pas le fil de travail
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| process(&job, &shared, &mut engines, &mut tm, t0)))
                    .unwrap_or_else(|_| Err("erreur interne (notée dans le journal)".into()));
                let via = match VIA.with(|v| v.get()) {
                    1 => " par Google",
                    2 => " par le PC",
                    3 => " par Google et le PC",
                    _ => "",
                };
                let ms = t0.elapsed().as_millis();
                let kept = shared.images.lock().map(|c| c.len()).unwrap_or(0);
                let detail = if tm.read > 0 {
                    format!(" (image {} ms {}, lecture {} ms, {} relue(s), traduction {} ms{via})", tm.image, if job.data.is_some() && job.url.starts_with("http") { "décodée par l'onglet".to_string() } else if tm.from_page { "reprise de la page".to_string() } else { format!("téléchargée, {kept} gardée(s)") }, tm.read, tm.reread, tm.translate)
                } else {
                    String::new()
                };
                let host = if job.private { "onglet privé".to_string() } else { job.url.split('/').nth(2).unwrap_or("page").to_string() };
                match &r {
                    Ok(v) => log(format!(
                        "scans : {host} → {} bulle(s){}, langue {}, {} ligne(s) lue(s), {}{ms} ms{detail}",
                        v["blocks"].as_array().map(|a| a.len()).unwrap_or(0),
                        match v["pending"].as_u64().unwrap_or(0) { 0 => String::new(), n => format!(" ({n} en attente de traduction)") },
                        v["lang"].as_str().unwrap_or("?"),
                        v["lines"].as_u64().unwrap_or(0),
                        if v["cached"].as_bool() == Some(true) { "déjà traduite, " } else { "" }
                    )),
                    Err(_) if tm.avif.is_some() => log(format!("scans : {host} → image AVIF, décodée par l'onglet")),
                    Err(_) if tm.need => {}
                    Err(e) => log(format!("scans : {host} → échec : {e}")),
                }
                let mut msg = match r {
                    Ok(mut v) => {
                        v["id"] = json!(job.rid);
                        v["ok"] = json!(true);
                        v
                    }
                    Err(e) => match tm.avif.take() {
                        Some(b) => json!({"id": job.rid, "ok": false, "error": e, "avif": rustngo::util::b64_encode(&b)}),
                        None if tm.need => json!({"id": job.rid, "ok": false, "need": true}),
                        None => json!({"id": job.rid, "ok": false, "error": e}),
                    },
                };
                msg["rng"] = json!("scans");
                reply(job.tab, msg.to_string());
                shared.save_phrases(false);
            }
        });
    }
    Workers { img: tx, text: ttx }
}

/// Traduit des textes de langue quelconque en français. Renvoie, pour chacun, la traduction finie
/// (None : déjà en français, rien à traduire, ou service indisponible) et la langue détectée.
fn translate_auto(sh: &Shared, texts: &[String], spoken: bool) -> (Vec<Option<String>>, String) {
    use rustngo::translate as tr;
    let mut out: Vec<Option<String>> = vec![None; texts.len()];
    let mut langs: HashMap<String, usize> = HashMap::new();
    let mut todo: Vec<usize> = Vec::new();
    if let Ok(c) = sh.auto.lock() {
        for (i, t) in texts.iter().enumerate() {
            if tr::skip(t) {
                continue;
            }
            match c.get(&format!("{}\u{1}{}", tr::target(), t.trim())) {
                Some((fr, l)) => {
                    *langs.entry(l.clone()).or_default() += 1;
                    if !tr::is_target(l) {
                        out[i] = Some(tr::finish(l, t, fr, spoken));
                    }
                }
                None => todo.push(i),
            }
        }
    }
    let parts: Vec<&str> = todo.iter().map(|i| texts[*i].trim()).collect();
    let groups = tr::batches(&parts, 4500);
    // plusieurs paquets en parallèle (fichiers de sous-titres entiers)
    let results: Vec<(Vec<usize>, Option<Vec<(String, String)>>)> = std::thread::scope(|sc| {
        let mut hs = Vec::new();
        for chunk in groups.chunks(3) {
            for g in chunk {
                let p: Vec<&str> = g.iter().map(|k| parts[*k]).collect();
                hs.push((g.clone(), sc.spawn(move || translate_auto_batch(sh, &p))));
            }
        }
        hs.into_iter().map(|(g, h)| (g, h.join().ok().flatten())).collect()
    });
    for (g, r) in results {
        let Some(r) = r else { continue };
        if let Ok(mut c) = sh.auto.lock() {
            if c.len() > 40_000 {
                c.clear();
            }
            for (k, (fr, l)) in g.iter().zip(r) {
                let i = todo[*k];
                *langs.entry(l.clone()).or_default() += 1;
                c.insert(format!("{}\u{1}{}", tr::target(), texts[i].trim()), (fr.clone(), l.clone()));
                if !tr::is_target(&l) {
                    out[i] = Some(tr::finish(&l, &texts[i], &fr, spoken));
                }
            }
        }
    }
    let lang = langs.into_iter().max_by_key(|(_, n)| *n).map(|(l, _)| l).unwrap_or_default();
    (out, lang)
}

/// Service de traduction à utiliser : celui choisi dans les réglages. Le traducteur du PC (OPUS-MT)
/// traduit vers le français, l'anglais et le chinois, comme l'interface.
fn effective_mode(sh: &Shared) -> Option<u8> {
    Some(sh.local.mode())
}

/// Un paquet de textes, langue détectée : premier service de Google, sinon le second.
fn translate_auto_batch(sh: &Shared, parts: &[&str]) -> Option<Vec<(String, String)>> {
    let Some(mode) = effective_mode(sh) else { return None };
    let local = || -> Option<Vec<(String, String)>> {
        let (out, src) = sh.local.translate("auto", parts)?;
        Some(out.into_iter().zip(parts).map(|(o, p)| match o {
            Some(fr) => (fr, src.clone()),
            None => (p.to_string(), rustngo::translate::target().to_string()),
        }).collect())
    };
    if mode == super::local::LOCAL_ONLY {
        return local();
    }
    let r = translate_auto_online(sh, parts);
    if r.is_none() && mode == super::local::AUTO {
        return local();
    }
    r
}

fn translate_auto_online(sh: &Shared, parts: &[&str]) -> Option<Vec<(String, String)>> {
    use rustngo::translate as tr;
    if let Ok(p) = sh.google_pause.lock() {
        if p.map(|t| std::time::Instant::now() < t).unwrap_or(false) {
            return None;
        }
    }
    // une réplique de plusieurs lignes est envoyée sur une seule
    let flat: Vec<String> = parts.iter().map(|p| p.replace('\n', " ")).collect();
    if sh.gtx_ok() {
        match sys::http_get(&tr::url_auto(&flat.join("\n")), &[("Accept", "application/json")]) {
            Ok((200, body)) => {
                if let Some((out, lang)) = tr::parse_auto(&body) {
                    let v: Vec<&str> = out.split('\n').collect();
                    if v.len() == parts.len() {
                        return Some(v.into_iter().map(|x| (x.trim().to_string(), lang.clone())).collect());
                    }
                }
            }
            Ok((code, _)) if code == 429 || code == 403 => sh.gtx_refused(code),
            _ => {}
        }
    }
    let refs: Vec<&str> = flat.iter().map(|s| s.as_str()).collect();
    match sys::http_get(&tr::url_auto_multi(&refs), &[("Accept", "application/json")]) {
        Ok((200, body)) => tr::parse_auto_multi(&body, parts.len()),
        Ok((code, _)) => {
            if code == 429 || code == 403 || code >= 500 {
                if let Ok(mut p) = sh.google_pause.lock() {
                    *p = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
                }
                (sh.log)(format!("traduction : Google refuse pour l'instant (code {code})"));
            }
            None
        }
        Err(_) => None,
    }
}

/// Le cache des pages traduites reste sous 4 000 fichiers (les plus anciens partent).
fn prune_cache(dir: &std::path::Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= 4000 {
        return;
    }
    files.sort();
    for (_, p) in files.iter().take(files.len() - 3000) {
        let _ = std::fs::remove_file(p);
    }
}

fn get_engine(engines: &mut HashMap<Lang, Option<OcrEngine>>, l: Lang) -> Option<OcrEngine> {
    engines.entry(l).or_insert_with(|| engine_for(l)).clone()
}

/// Image AVIF (Windows ne la lit qu'avec l'extension AV1 du Store ; le moteur de l'onglet, lui, la lit toujours).
fn is_avif(bytes: &[u8]) -> bool {
    bytes.len() > 12 && &bytes[4..8] == b"ftyp" && (&bytes[8..12] == b"avif" || &bytes[8..12] == b"avis")
}

const AVIF_TO_PAGE: &str = "image AVIF : décodage confié à l'onglet";

/// Format d'image que Windows ne sait pas lire sans extension (AVIF) ou réponse qui n'est pas une image.
fn sniff(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > 12 && &bytes[4..8] == b"ftyp" && (&bytes[8..12] == b"avif" || &bytes[8..12] == b"avis") {
        return Err("format AVIF non lisible par Windows".into());
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(64)]).to_ascii_lowercase();
    if head.trim_start().starts_with('<') {
        return Err("le site a renvoyé une page au lieu de l'image".into());
    }
    Ok(())
}

fn process(job: &Job, sh: &Shared, engines: &mut HashMap<Lang, Option<OcrEngine>>, tm: &mut Timing, t0: std::time::Instant) -> Result<Value, String> {
    // 1. l'image (ou sa traduction déjà faite)
    let bytes = match &job.data {
        Some(d) => d.clone(),
        None => {
            if !public_url(&job.url) {
                return Err("adresse d'image refusée".into());
            }
            Vec::new()
        }
    };
    if let Some(z) = job.zone {
        return process_zone(job, sh, engines, z, bytes, tm);
    }
    // image décodée par l'onglet (AVIF) : la traduction reste rangée sous l'adresse de l'image
    let key_src: &[u8] = if job.data.is_none() || job.url.starts_with("http") { job.url.as_bytes() } else { &bytes };
    // la version fait partie de la clé : une mise à jour qui lit mieux relit les pages
    let ckey = format!("{:016x}-{}-{}-{}", fnv(key_src), job.lang.map(|l| l.code()).unwrap_or("auto"), rustngo::scans::target().code(), env!("CARGO_PKG_VERSION"));
    let cfile = sh.cache.join(format!("{ckey}.json"));
    let analysis: Value = match std::fs::read_to_string(&cfile).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        Some(mut v) => {
            v["cached"] = json!(true);
            v
        }
        None => {
            let ti = std::time::Instant::now();
            let from_page = if job.data.is_none() { sh.images.lock().ok().and_then(|c| c.get(&job.url)).filter(|b| sniff(b).is_ok()) } else { None };
            if job.data.is_none() && from_page.is_none() && job.ask {
                tm.need = true;
                return Err("image demandée à l'onglet".into());
            }
            let bytes = if job.data.is_some() {
                tm.from_page = true;
                bytes
            } else if let Some(b) = from_page {
                tm.from_page = true;
                (*b).clone()
            } else {
                let (status, body) = sys::http_get_public(
                    &job.url,
                    &[("Referer", job.referer.as_str()), ("Accept", "image/jpeg,image/png,image/gif;q=0.9,image/webp;q=0.8,*/*;q=0.5")],
                    25 * 1024 * 1024,
                )?;
                if status != 200 {
                    return Err(format!("image refusée par le site (code {status})"));
                }
                body
            };
            if job.data.is_none() && is_avif(&bytes) {
                tm.avif = Some(bytes);
                return Err(AVIF_TO_PAGE.into());
            }
            sniff(&bytes)?;
            let img = decode(&bytes)?;
            tm.image = ti.elapsed().as_millis();
            if job.data.is_some() && job.url.starts_with("http") {
                // gardée pour l'outil « Entourer une bulle oubliée » sur cette image
                if let Ok(mut c) = sh.images.lock() {
                    c.put(job.url.clone(), bytes.clone());
                }
            }
            let (v, lines) = analyze_image(job, sh, engines, &img, tm, t0)?;
            if v.get("missing").is_none() && !job.private {
                let _ = std::fs::write(&cfile, v.to_string());
                if sh.study_on() && !lines.is_empty() {
                    sh.keep_page(job, &bytes, &lines, &v);
                }
            }
            v
        }
    };
    if analysis.get("missing").is_some() {
        return Ok(analysis);
    }
    // 2. bulles restées sans traduction (Google indisponible la dernière fois) : nouvel essai
    let lang = analysis["lang"].as_str().and_then(Lang::from_code).unwrap_or(Lang::En);
    let mut analysis = analysis;
    // scans déjà dans la langue de l'interface (anglais avec RustNgo en anglais…) : rien à traduire
    if lang.same_as_target() {
        analysis["blocks"] = json!([]);
        analysis["pending"] = json!(0);
        analysis["same"] = json!(true);
        return Ok(analysis);
    }
    let empty: Vec<usize> = analysis["blocks"]
        .as_array()
        .map(|a| a.iter().enumerate().filter(|(_, b)| b["raw"].as_str().unwrap_or("").is_empty() && scans::short(lang, b["src"].as_str().unwrap_or("")).is_none()).map(|(i, _)| i).collect())
        .unwrap_or_default();
    if !empty.is_empty() && analysis["cached"].as_bool() == Some(true) {
        let blocks: Vec<scans::Block> = empty
            .iter()
            .map(|i| {
                let b = &analysis["blocks"][*i];
                scans::Block { x: 0.0, y: 0.0, w: 0.0, h: 0.0, text: b["src"].as_str().unwrap_or("").to_string(), vertical: false, size: 0.0 }
            })
            .collect();
        let raw = first_draft(sh, lang, &blocks, !job.private);
        let mut fixed = false;
        for (k, i) in empty.iter().enumerate() {
            if let Some(r) = &raw[k] {
                analysis["blocks"][*i]["raw"] = json!(r);
                fixed = true;
            }
        }
        if fixed && !job.private {
            let mut save = analysis.clone();
            if let Some(o) = save.as_object_mut() {
                o.remove("cached");
            }
            let _ = std::fs::write(&cfile, save.to_string());
        }
    }
    // 3. adaptation maison avec la mémoire actuelle de la série (corrections comprises)
    let mut pending = 0usize;
    let mem = sh.memory.lock().map(|m| m.clone()).unwrap_or_default();
    let series = mem.get(&job.series);
    let mut blocks = Vec::new();
    for b in analysis["blocks"].as_array().cloned().unwrap_or_default() {
        let src = b["src"].as_str().unwrap_or("");
        let raw = b["raw"].as_str().unwrap_or("");
        let kind = b["style"]["kind"].as_str().unwrap_or("dialogue");
        let t = if raw.is_empty() {
            match scans::short(lang, src) {
                Some(s) => scans::Translated { raw: String::new(), fr: scans::typo(&s), from: "maison".into() },
                None => {
                    pending += 1;
                    continue;
                }
            }
        } else {
            scans::adapt(lang, src, raw, kind, series)
        };
        // traduction inventée (bruit donné au traducteur) : la bulle garde son texte d'origine
        if t.from != "memoire" && scans::suspicious(src, &t.fr) {
            continue;
        }
        let mut b = b.clone();
        b["fr"] = json!(t.fr);
        b["from"] = json!(t.from);
        blocks.push(b);
    }
    let mut out = analysis.clone();
    out["blocks"] = json!(blocks);
    out["pending"] = json!(pending);
    Ok(out)
}

/// Image de la page : fournie par elle, déjà reçue par l'onglet, ou téléchargée.
fn image_bytes(job: &Job, sh: &Shared, given: Vec<u8>) -> Result<Vec<u8>, String> {
    if job.data.is_some() {
        return Ok(given);
    }
    if let Some(b) = sh.images.lock().ok().and_then(|c| c.get(&job.url)).filter(|b| sniff(b).is_ok()) {
        return Ok((*b).clone());
    }
    let (status, body) = sys::http_get_public(
        &job.url,
        &[("Referer", job.referer.as_str()), ("Accept", "image/jpeg,image/png,image/gif;q=0.9,image/webp;q=0.8,*/*;q=0.5")],
        25 * 1024 * 1024,
    )?;
    if status != 200 {
        return Err(format!("image refusée par le site (code {status})"));
    }
    Ok(body)
}

/// Bulle oubliée, entourée à la main : relue agrandie, traduite, ajoutée à la traduction de l'image.
fn process_zone(job: &Job, sh: &Shared, engines: &mut HashMap<Lang, Option<OcrEngine>>, z: [f32; 4], given: Vec<u8>, tm: &mut Timing) -> Result<Value, String> {
    let bytes = image_bytes(job, sh, given)?;
    if job.data.is_none() && is_avif(&bytes) {
        tm.avif = Some(bytes);
        return Err(AVIF_TO_PAGE.into());
    }
    sniff(&bytes)?;
    let img = decode(&bytes)?;
    let x0 = z[0].max(0.0) as usize;
    let y0 = z[1].max(0.0) as usize;
    let x1 = ((z[0] + z[2]) as usize).min(img.w);
    let y1 = ((z[1] + z[3]) as usize).min(img.h);
    if x1 <= x0 + 6 || y1 <= y0 + 6 {
        return Err("zone trop petite".into());
    }
    let r = [x0, y0, x1, y1];
    let md = max_dim() as f32;
    let f = (2.0f32).min(md / (x1 - x0).max(y1 - y0) as f32).max(0.5);
    // langue : celle choisie, celle de l'onglet, sinon la première qui lit du texte
    let installed: Vec<Lang> = Lang::ALL.iter().copied().filter(|l| get_engine(engines, *l).is_some()).collect();
    let known = sh.tab_lang.lock().ok().and_then(|m| m.get(&job.tab).copied());
    let mut order: Vec<Lang> = Vec::new();
    for l in [job.lang, known].into_iter().flatten().chain([Lang::Ko, Lang::Ja, Lang::Zh, Lang::En]) {
        if !order.contains(&l) && installed.contains(&l) {
            order.push(l);
        }
    }
    let mut found: Option<(Lang, Vec<Line>)> = None;
    for l in order {
        let Some(eng) = get_engine(engines, l) else { continue };
        let mut lines = recognize_region(&eng, &img, r, f, None);
        if lines.is_empty() && (f - 1.0).abs() > 0.1 {
            lines = recognize_region(&eng, &img, r, 1.0, None);
        }
        let txt: String = lines.iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join(" ");
        if txt.chars().filter(|c| c.is_alphanumeric()).count() == 0 {
            continue;
        }
        let ok = job.lang.is_some() || known.is_some() || scans::detect(&txt).map(|d| d == l).unwrap_or(true);
        if ok {
            found = Some((l, lines));
            break;
        }
    }
    let Some((lang, lines)) = found else { return Err("aucun texte lu dans la zone".into()) };
    let blocks = scans::group(&lines, lang);
    if blocks.is_empty() {
        return Err("aucun texte lu dans la zone".into());
    }
    let mut sizes: Vec<f32> = blocks.iter().map(|b| b.size).collect();
    sizes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let page_size = sizes[sizes.len() / 2];
    let view = scans::Img { w: img.w, h: img.h, px: &img.px };
    let raw = first_draft(sh, lang, &blocks, !job.private);
    let found: Vec<Value> = blocks
        .iter()
        .enumerate()
        .map(|(i, b)| json!({"x": b.x, "y": b.y, "w": b.w, "h": b.h, "vertical": b.vertical, "size": b.size, "src": b.text, "raw": raw[i].clone().unwrap_or_default(), "style": scans::analyze(&view, b, page_size)}))
        .collect();
    // ajoutée à la traduction gardée de l'image : elle sera là au prochain passage (jamais en privé)
    let key_src: &[u8] = if job.data.is_none() || job.url.starts_with("http") { job.url.as_bytes() } else { &bytes };
    for pref in [job.lang.map(|l| l.code()).unwrap_or("auto"), "auto"].into_iter().filter(|_| !job.private) {
        let cfile = sh.cache.join(format!("{:016x}-{}-{}-{}.json", fnv(key_src), pref, rustngo::scans::target().code(), env!("CARGO_PKG_VERSION")));
        if let Some(mut v) = std::fs::read_to_string(&cfile).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            if let Some(arr) = v["blocks"].as_array_mut() {
                arr.extend(found.iter().cloned());
                let _ = std::fs::write(&cfile, v.to_string());
            }
            break;
        }
    }
    let mem = sh.memory.lock().map(|m| m.clone()).unwrap_or_default();
    let series = mem.get(&job.series);
    let mut out = Vec::new();
    for b in found {
        let src = b["src"].as_str().unwrap_or("").to_string();
        let rawt = b["raw"].as_str().unwrap_or("").to_string();
        let kind = b["style"]["kind"].as_str().unwrap_or("dialogue").to_string();
        let t = if rawt.is_empty() {
            match scans::short(lang, &src) {
                Some(s) => scans::Translated { raw: String::new(), fr: scans::typo(&s), from: "maison".into() },
                None => continue,
            }
        } else {
            scans::adapt(lang, &src, &rawt, &kind, series)
        };
        if t.from != "memoire" && scans::suspicious(&src, &t.fr) {
            continue;
        }
        let mut b = b.clone();
        b["fr"] = json!(t.fr);
        b["from"] = json!(t.from);
        out.push(b);
    }
    Ok(json!({"zone": true, "lang": lang.code(), "w": img.w, "h": img.h, "lines": lines.len(), "blocks": out}))
}

/// Lecture et premier jet de traduction d'une image (résultat mis en cache, sans l'adaptation).
fn analyze_image(job: &Job, sh: &Shared, engines: &mut HashMap<Lang, Option<OcrEngine>>, img: &Decoded, tm: &mut Timing, t0: std::time::Instant) -> Result<(Value, Vec<Line>), String> {
    let tr0 = std::time::Instant::now();
    let installed: Vec<Lang> = Lang::ALL.iter().copied().filter(|l| get_engine(engines, *l).is_some()).collect();
    let known = sh.tab_lang.lock().ok().and_then(|m| m.get(&job.tab).copied());
    let mut order: Vec<Lang> = Vec::new();
    for l in [job.lang, known].into_iter().flatten().chain([Lang::Ko, Lang::Ja, Lang::Zh, Lang::En]) {
        if !order.contains(&l) && installed.contains(&l) {
            order.push(l);
        }
    }
    if order.is_empty() || job.lang.map(|l| !installed.contains(&l)).unwrap_or(false) {
        let missing: Vec<&str> = Lang::ALL.iter().filter(|l| !installed.contains(l)).map(|l| l.code()).collect();
        return Ok((json!({"missing": missing, "blocks": [], "lang": job.lang.map(|l| l.code())}), Vec::new()));
    }
    let band = ((max_dim() as f32 / read_factor(img.w, max_dim())) as usize).min(1400).max(200);
    let bands = content_bands(img, band);
    if bands.is_empty() {
        return Ok((json!({"lang": order[0].code(), "w": img.w, "h": img.h, "lines": 0, "blocks": []}), Vec::new()));
    }
    let mut lang = order[0];
    // langue automatique : décidée sur la première bande qui contient du texte, pas sur toute l'image
    if job.lang.is_none() && known.is_none() {
        'detect: for bd in bands.iter().take(4) {
            for cand in &order {
                let Some(eng) = get_engine(engines, *cand) else { continue };
                let lines = recognize(&eng, img, std::slice::from_ref(bd))?;
                let txt: String = lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ");
                if txt.chars().filter(|c| c.is_alphanumeric()).count() < 3 {
                    continue 'detect; // bande sans texte : on essaie la suivante
                }
                if let Some(found) = scans::detect(&txt).filter(|f| installed.contains(f)) {
                    lang = found;
                    if let Ok(mut m) = sh.tab_lang.lock() {
                        m.insert(job.tab, found);
                    }
                    break 'detect;
                }
            }
        }
    }
    let eng = get_engine(engines, lang).ok_or("lecture indisponible")?;
    let mut lines = recognize(&eng, img, &bands)?;
    let dbg = std::env::var("RUSTNGO_OCR_DEBUG").is_ok();
    if dbg {
        eprintln!("OCR 1re lecture : {:?}", lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>());
    }
    // relecture de chaque bulle, agrandie : moins de lettres mal lues, lignes oubliées retrouvées.
    // Elle s'arrête d'elle-même pour que l'image reste sous les 2 secondes.
    let md = max_dim() as f32;
    let first_pass = tr0.elapsed().as_millis();
    for b in scans::group(&lines, lang) {
        // la relecture a sa propre enveloppe de temps (le téléchargement ne la prive plus de place)
        if tr0.elapsed().as_millis() > first_pass + 700 || t0.elapsed().as_millis() > 2600 {
            break;
        }
        let (px, py) = ((b.size * 0.6).max(10.0), (b.size * 1.3).max(12.0));
        let r = [(b.x - px).max(0.0) as usize, (b.y - py).max(0.0) as usize, ((b.x + b.w + px) as usize).min(img.w), ((b.y + b.h + py) as usize).min(img.h)];
        let f2 = (34.0 / b.size.max(4.0)).clamp(1.25, 2.5);
        if (r[2] - r[0]) as f32 * f2 > md || (r[3] - r[1]) as f32 * f2 > md {
            continue;
        }
        let new = recognize_region(&eng, img, r, f2, None);
        let inside = |l: &Line| {
            let (cx, cy) = (l.x + l.w / 2.0, l.y + l.h / 2.0);
            cx >= r[0] as f32 && cx <= r[2] as f32 && cy >= r[1] as f32 && cy <= r[3] as f32
        };
        let join = |v: Vec<&Line>| v.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ");
        let old_text = join(lines.iter().filter(|l| inside(l)).collect());
        let new_text = join(new.iter().collect());
        let count = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).count();
        let (n0, n1) = (count(&old_text), count(&new_text));
        if new.is_empty() || n1 * 10 < n0 * 7 {
            continue; // relecture plus pauvre : on garde la première
        }
        let (q0, q1) = (scans::ocr_quality(lang, &old_text), scans::ocr_quality(lang, &new_text));
        // une relecture qui corrige quelques lettres, oui ; une qui remplace le texte par autre chose, non
        if (q1 > q0 || (q1 == q0 && n1 > n0)) && scans::rereading_fixes(&old_text, &new_text) {
            if dbg {
                eprintln!("OCR relecture : {old_text:?} → {new_text:?}");
            }
            lines.retain(|l| !inside(l));
            lines.extend(new);
            tm.reread += 1;
        }
    }
    // bulles où il reste de l'encre que personne n'a lue (ligne oubliée sous les autres, bulle entière
    // sautée, souvent sur les longues pages) : relues seules, agrandies, le dessin autour blanchi
    let budget = tr0.elapsed().as_millis() + 700;
    let view = scans::Img { w: img.w, h: img.h, px: &img.px };
    for m in scans::missed_bubbles(&view, &lines, 8) {
        if tr0.elapsed().as_millis() > budget || t0.elapsed().as_millis() > 2600 {
            break;
        }
        let (cw, ch) = (m.r[2] - m.r[0], m.r[3] - m.r[1]);
        let f2 = (34.0 / m.size).clamp(1.0, 2.5).min(md / cw.max(ch) as f32);
        let mut new = recognize_region(&eng, img, m.r, f2, Some(&m));
        // une ligne coupée par le bord de l'image (bulle à cheval sur deux images) se lit mal : laissée de côté
        new.retain(|l| l.y > 1.5 && l.y + l.h < img.h as f32 - 1.5);
        // miettes du contour lues comme des lettres : bien plus petites que les vraies lignes de la bulle
        let tall = new.iter().map(|l| l.h).fold(0.0f32, f32::max);
        new.retain(|l| l.h >= tall * 0.45);
        // lignes de cette bulle (pas celles d'une voisine qui déborde dans son rectangle)
        let inside = |l: &Line| m.covers((l.x + l.w / 2.0).max(0.0) as usize, (l.y + l.h / 2.0).max(0.0) as usize);
        let join = |v: Vec<&Line>| v.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ");
        let count = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).count();
        let (old_text, new_text) = (join(lines.iter().filter(|l| inside(l)).collect()), join(new.iter().collect()));
        let (n0, n1) = (count(&old_text), count(&new_text));
        let (q0, q1) = (scans::ocr_quality(lang, &old_text), scans::ocr_quality(lang, &new_text));
        // gardée si elle trouve plus de lettres, lues proprement, sans perdre ce qui était déjà lu
        // (la relecture d'une bulle hérissée peut lire ses pointes comme des lettres)
        if dbg {
            eprintln!("OCR bulle oubliée {:?} : {old_text:?} → {new_text:?}", m.r);
        }
        if scans::rereading_keeps(&old_text, &new_text) && n1 >= n0 + 2 && q1 >= q0 && q1 >= 1.0 {
            lines.retain(|l| !inside(l));
            lines.extend(new);
            tm.reread += 1;
        }
    }
    tm.read = tr0.elapsed().as_millis();
    let n_lines = lines.len();
    let blocks = scans::group(&lines, lang);
    if blocks.is_empty() {
        return Ok((json!({"lang": lang.code(), "w": img.w, "h": img.h, "lines": n_lines, "blocks": []}), lines));
    }
    let mut sizes: Vec<f32> = blocks.iter().map(|b| b.size).collect();
    sizes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let page_size = sizes[sizes.len() / 2];
    let marks: Vec<String> = match sh.marks.lock() {
        Ok(mut m) => {
            for w in lines.iter().filter_map(|l| scans::watermark_word(&l.text)) {
                if !m.contains(&w) {
                    m.push(w);
                }
            }
            let n = m.len();
            if n > 20 {
                m.drain(..n - 20);
            }
            m.clone()
        }
        Err(_) => Vec::new(),
    };
    let blocks: Vec<scans::Block> = blocks.into_iter().filter(|b| !scans::noise(lang, b, page_size) && !scans::watermark_piece(&b.text, &marks)).collect();
    if blocks.is_empty() {
        return Ok((json!({"lang": lang.code(), "w": img.w, "h": img.h, "lines": n_lines, "blocks": []}), lines));
    }
    let view = scans::Img { w: img.w, h: img.h, px: &img.px };
    let styles: Vec<scans::Style> = scans::analyze_page(&view, &blocks, page_size);
    let tt = std::time::Instant::now();
    let raw = first_draft(sh, lang, &blocks, !job.private);
    tm.translate = tt.elapsed().as_millis();
    let out: Vec<Value> = blocks
        .iter()
        .enumerate()
        .map(|(i, b)| json!({"x": b.x, "y": b.y, "w": b.w, "h": b.h, "vertical": b.vertical, "size": b.size, "src": b.text, "raw": raw[i].clone().unwrap_or_default(), "style": styles[i]}))
        .collect();
    Ok((json!({"lang": lang.code(), "w": img.w, "h": img.h, "lines": n_lines, "blocks": out}), lines))
}

/// Premier jet de traduction : phrases déjà vues reprises telles quelles, les autres envoyées
/// à Google par paquets (noms et termes protégés).
fn first_draft(sh: &Shared, lang: Lang, blocks: &[scans::Block], persist: bool) -> Vec<Option<String>> {
    // déjà dans la langue de l'interface : rien à demander à Google
    if lang.same_as_target() {
        return vec![None; blocks.len()];
    }
    // une phrase coupée entre plusieurs bulles est traduite d'un seul tenant, puis répartie entre elles
    let chains = scans::chains(lang, blocks);
    if chains.iter().all(|c| c.len() == 1) {
        return draft_units(sh, lang, blocks, persist);
    }
    let units: Vec<scans::Block> = chains
        .iter()
        .map(|c| {
            let mut u = blocks[c[0]].clone();
            if c.len() > 1 {
                u.text = c.iter().map(|i| blocks[*i].text.replace('\n', " ")).collect::<Vec<_>>().join(" ");
            }
            u
        })
        .collect();
    let got = draft_units(sh, lang, &units, persist);
    let mut raw: Vec<Option<String>> = vec![None; blocks.len()];
    for (u, c) in chains.iter().enumerate() {
        let Some(t) = &got[u] else { continue };
        if c.len() == 1 {
            raw[c[0]] = Some(t.clone());
            continue;
        }
        let sources: Vec<&str> = c.iter().map(|i| blocks[*i].text.as_str()).collect();
        let parts = scans::split_translation(t, &sources);
        if parts.iter().any(|p| p.is_empty()) {
            // trop court pour être réparti : chaque bulle sera traduite seule
            let single = draft_units(sh, lang, &c.iter().map(|i| blocks[*i].clone()).collect::<Vec<_>>(), persist);
            for (k, i) in c.iter().enumerate() {
                raw[*i] = single[k].clone();
            }
        } else {
            for (k, i) in c.iter().enumerate() {
                raw[*i] = Some(parts[k].clone());
            }
        }
    }
    raw
}

/// Premier jet pour des bulles (ou des phrases déjà réunies) : reprises de la mémoire, sinon Google.
fn draft_units(sh: &Shared, lang: Lang, blocks: &[scans::Block], persist: bool) -> Vec<Option<String>> {
    // premier jet : bulles déjà vues reprises telles quelles, les autres en une requête par paquet
    let prepared: Vec<String> = blocks.iter().map(|b| scans::sentence_case(lang, &b.text)).collect();
    let mut raw: Vec<Option<String>> = vec![None; blocks.len()];
    // la mémoire des phrases (sur le disque) est en français : seulement quand on traduit en français
    let fr = rustngo::scans::target() == rustngo::scans::Target::Fr;
    let persist = persist && fr;
    if let (true, Ok(cache)) = (fr, sh.phrases.lock()) {
        for (i, p) in prepared.iter().enumerate() {
            raw[i] = cache.get(&(lang, scans::key(p))).cloned();
        }
    }
    let todo: Vec<usize> = (0..blocks.len()).filter(|i| raw[*i].is_none()).collect();
    // bégaiement de tête et vague finale : retirés pour la traduction, remis sur le français
    let decor: Vec<(String, scans::Decor)> = todo.iter().map(|i| scans::undecorate(&prepared[*i])).collect();
    let protected: Vec<(String, Vec<String>)> = decor.iter().map(|(t, _)| scans::protect(lang, t)).collect();
    let texts: Vec<String> = protected.iter().map(|(t, _)| t.replace('\n', " ")).collect();
    let mut got: Vec<Option<String>> = vec![None; texts.len()];
    for batch in scans::batches(&texts) {
        let parts: Vec<&str> = batch.iter().map(|i| texts[*i].as_str()).collect();
        if let Some(out) = translate_batch(sh, lang, &parts) {
            for (k, i) in batch.iter().enumerate() {
                got[*i] = Some(out[k].clone());
            }
        }
    }
    for (k, i) in todo.iter().enumerate() {
        let first = match (&got[k], protected[k].1.is_empty()) {
            (Some(r), true) => Some(r.clone()),
            (Some(r), false) => scans::restore(r, &protected[k].1).or_else(|| translate_batch(sh, lang, &[decor[k].0.as_str()]).and_then(|v| v.into_iter().next())),
            (None, _) => None,
        }
        .map(|f| scans::redecorate(&f, &decor[k].1));
        if let (Some(f), true, Ok(mut cache)) = (&first, persist, sh.phrases.lock()) {
            if cache.len() > 30_000 {
                cache.clear();
            }
            cache.insert((lang, scans::key(&prepared[*i])), f.clone());
            if let Ok(mut n) = sh.phrases_new.lock() {
                n.0 += 1;
            }
        }
        raw[*i] = first;
    }
    raw
}

/// Traduit un paquet de bulles : premier service de Google, sinon le second.
/// Si Google demande de ralentir, plus aucune demande pendant une minute (les bulles attendent).
/// Traduction sur le PC d'un paquet de bulles (le texte reste tel quel s'il est déjà dans la langue de l'interface).
fn local_batch(sh: &Shared, src: &str, parts: &[&str]) -> Option<Vec<String>> {
    let t0 = std::time::Instant::now();
    let (out, _) = sh.local.translate(src, parts)?;
    let v: Vec<String> = out.into_iter().zip(parts).map(|(o, p)| o.unwrap_or_else(|| p.to_string())).collect();
    if t0.elapsed().as_millis() > 4000 {
        (sh.log)(format!("traducteur local : {} bulle(s) en {} ms", parts.len(), t0.elapsed().as_millis()));
    }
    Some(v)
}

thread_local! {
    /// services qui ont traduit l'image en cours, pour le journal : 1 Google, 2 le PC
    pub(crate) static VIA: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

fn translate_batch(sh: &Shared, lang: Lang, parts: &[&str]) -> Option<Vec<String>> {
    if parts.is_empty() {
        return Some(Vec::new());
    }
    if let Some(v) = essai_batch(parts) {
        return Some(v);
    }
    // le traducteur du PC (modèles OPUS-MT) traduit vers la langue de l'interface (français, anglais, chinois)
    let Some(mode) = effective_mode(sh) else { return None };
    // pas de modèle du PC pour cette langue (turc) : Google seulement, sauf si le réglage l'interdit
    if !rustngo::scans::target().offline() {
        if mode == super::local::LOCAL_ONLY {
            no_offline_note(sh);
            return None;
        }
        return match translate_batch_online(sh, lang, parts) {
            Ok(v) => {
                VIA.with(|x| x.set(x.get() | 1));
                Some(v)
            }
            Err(_) => None,
        };
    }
    let on_pc = |sh: &Shared| {
        let r = local_batch(sh, lang.code(), parts);
        if r.is_some() {
            VIA.with(|v| v.set(v.get() | 2));
        }
        r
    };
    if mode == super::local::LOCAL_ONLY {
        return on_pc(sh);
    }
    match translate_batch_online(sh, lang, parts) {
        Ok(v) => {
            VIA.with(|x| x.set(x.get() | 1));
            Some(v)
        }
        Err(why) if mode == super::local::AUTO => {
            // une ligne par minute au plus : pourquoi le PC prend le relais
            static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            if now >= LAST.load(std::sync::atomic::Ordering::Relaxed) + 60 {
                LAST.store(now, std::sync::atomic::Ordering::Relaxed);
                (sh.log)(format!("scans : Google indisponible ({why}), traduction par le PC"));
            }
            on_pc(sh)
        }
        Err(_) => None,
    }
}

/// Une ligne par minute au plus dans le journal : traducteur du PC seul, langue sans modèle.
fn no_offline_note(sh: &Shared) {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if now >= LAST.load(std::sync::atomic::Ordering::Relaxed) + 60 {
        LAST.store(now, std::sync::atomic::Ordering::Relaxed);
        (sh.log)(format!("scans : pas de traducteur du PC vers « {} » ; régler le traducteur sur Auto ou En ligne", rustngo::scans::target().code()));
    }
}

/// Banc d'essai du rendu (porte 1 de la traduction) : avec `RUSTNGO_SCANS_ESSAI=<tools/essai-bulles.json>`,
/// chaque bulle reçoit une phrase de test de la langue d'arrivée, sans traducteur ni Internet.
fn essai_batch(parts: &[&str]) -> Option<Vec<String>> {
    static PHRASES: std::sync::OnceLock<Option<Value>> = std::sync::OnceLock::new();
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let all = PHRASES.get_or_init(|| {
        let path = std::env::var_os("RUSTNGO_SCANS_ESSAI")?;
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    });
    let list: Vec<&str> = all.as_ref()?.get(rustngo::scans::target().code())?.as_array()?.iter().filter_map(|v| v.as_str()).collect();
    if list.is_empty() {
        return None;
    }
    Some(parts.iter().map(|_| list[N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % list.len()].to_string()).collect())
}

fn translate_batch_online(sh: &Shared, lang: Lang, parts: &[&str]) -> Result<Vec<String>, String> {
    if let Ok(p) = sh.google_pause.lock() {
        if p.map(|t| std::time::Instant::now() < t).unwrap_or(false) {
            return Err("pause d'une minute demandée par Google".into());
        }
    }
    let pause = |why: String| {
        if let Ok(mut p) = sh.google_pause.lock() {
            if p.map(|t| std::time::Instant::now() >= t).unwrap_or(true) {
                (sh.log)(format!("scans : Google refuse pour l'instant ({why}), nouvel essai dans 1 min"));
            }
            *p = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
        }
    };
    let joined = parts.join("\n");
    let mut why = String::new();
    if sh.gtx_ok() {
        match sys::http_get(&scans::google_url(lang, &joined), &[("Accept", "application/json")]) {
            Ok((200, body)) => {
                if let Some(out) = scans::parse_google(&body) {
                    let v: Vec<String> = out.split('\n').map(|x| x.trim().to_string()).collect();
                    if v.len() == parts.len() && v.iter().all(|x| !x.is_empty()) {
                        return Ok(v);
                    }
                    why = format!("{} réponse(s) pour {} bulle(s)", v.len(), parts.len());
                } else {
                    why = "réponse illisible".into();
                }
            }
            Ok((code, _)) => {
                if code == 429 || code == 403 {
                    sh.gtx_refused(code);
                }
                why = format!("code {code}");
            }
            Err(e) => why = e,
        }
    }
    let first = if why.is_empty() { String::new() } else { format!("premier service : {why} ; ") };
    match sys::http_get(&scans::google_url_multi(lang, parts), &[("Accept", "application/json")]) {
        Ok((200, body)) => scans::parse_google_multi(&body, parts.len()).ok_or_else(|| format!("{first}second service : réponse illisible")),
        Ok((code, _)) => {
            if code == 429 || code == 403 || code >= 500 {
                pause(format!("code {code}{}", if why.is_empty() { String::new() } else { format!(", premier service : {why}") }));
            }
            Err(format!("{first}second service : code {code}"))
        }
        Err(e) => Err(format!("{first}second service : {e}")),
    }
}

/// Essai manuel de la lecture Tesseract : RUSTNGO_OCR_IMAGE=image.png cargo test --bin RustNgo lecture_tesseract -- --ignored --nocapture
#[cfg(all(test, not(windows)))]
mod essais {
    use super::*;

    #[test]
    #[ignore]
    fn lecture_tesseract() {
        let path = std::env::var("RUSTNGO_OCR_IMAGE").expect("RUSTNGO_OCR_IMAGE");
        let bytes = std::fs::read(path).unwrap();
        gtk::init().ok();
        let img = decode(&bytes).unwrap();
        let eng = engine_for(Lang::Ko).expect("tesseract-ocr-kor");
        let bands = content_bands(&img, max_dim());
        let t = std::time::Instant::now();
        let lines = recognize(&eng, &img, &bands).unwrap();
        println!("{} bande(s), {} ligne(s) en {} ms", bands.len(), lines.len(), t.elapsed().as_millis());
        for l in &lines {
            println!("  {:?} @ ({:.0},{:.0}) {:.0}×{:.0}", l.text, l.x, l.y, l.w, l.h);
        }
        assert!(!lines.is_empty());
    }

    /// Bulles oubliées par la première lecture, relues seules (dessin autour blanchi).
    /// RUSTNGO_OCR_IMAGE=page.png cargo test --bin RustNgo bulles_oubliees -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bulles_oubliees() {
        let path = std::env::var("RUSTNGO_OCR_IMAGE").expect("RUSTNGO_OCR_IMAGE");
        let bytes = std::fs::read(path).unwrap();
        gtk::init().ok();
        let img = decode(&bytes).unwrap();
        let eng = engine_for(Lang::En).expect("tesseract-ocr-eng");
        let lines: Vec<Line> = match std::env::var("RUSTNGO_OCR_LINES").ok().and_then(|f| std::fs::read_to_string(f).ok()) {
            Some(t) => serde_json::from_value(serde_json::from_str::<Value>(&t).unwrap()["lines"].clone()).unwrap(),
            None => Vec::new(),
        };
        let view = scans::Img { w: img.w, h: img.h, px: &img.px };
        let t = std::time::Instant::now();
        let found = scans::missed_bubbles(&view, &lines, 8);
        println!("{} bulle(s) repérée(s) en {} ms", found.len(), t.elapsed().as_millis());
        for m in &found {
            let (cw, ch) = (m.r[2] - m.r[0], m.r[3] - m.r[1]);
            let f2 = (34.0 / m.size).clamp(1.0, 2.5).min(max_dim() as f32 / cw.max(ch) as f32);
            let mut new = recognize_region(&eng, &img, m.r, f2, Some(m));
            new.retain(|l| l.y > 1.5 && l.y + l.h < img.h as f32 - 1.5);
            let tall = new.iter().map(|l| l.h).fold(0.0f32, f32::max);
            new.retain(|l| l.h >= tall * 0.45);
            println!("  {:?} ×{f2:.2} → {:?}", m.r, new.iter().map(|l| format!("{} @{:.0},{:.0} {:.0}×{:.0}", l.text, l.x, l.y, l.w, l.h)).collect::<Vec<_>>());
        }
        assert!(!found.is_empty());
    }
}
