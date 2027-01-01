//! Import of PowerPoint files: a .pptx read into pixels and resolved values, and written as a Tela deck with its brand
//! library and pictures, with a list of what could not be carried over.

mod color;
mod emit;
mod flow;
mod geom;
mod model;
mod read;
mod tidy;

use std::collections::HashMap;
use std::path::Path;

pub use model::{Loss, LossKind};

use crate::fonts::FontSet;
use crate::{compile, Compiled, Diagnostic};

pub struct Imported {
    pub slides: usize,
    pub deck: String,
    pub brand: String,
    /// Picture files by their path under the deck's folder (`media/…`).
    pub media: Vec<(String, Vec<u8>)>,
    /// What was dropped or approximated, by slide.
    pub losses: Vec<Loss>,
    /// What the compiler says about the written deck.
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Default, Clone, Copy)]
pub struct Options {
    /// A deck written as a person would write it rather than as an exact copy: whole numbers, drawings as pictures,
    /// rows and columns where shapes land near enough, and no slide made worse than the exact one.
    pub tidy: bool,
}

/// Width of the slide as drawn to be compared, and how many pixels of it make one of the small picture.
const LOOK: f32 = 512.0;
const BLOCK: usize = 16;

/// A slide drawn small: each block of pixels averaged, so a hairline drawn as a vector and as a picture look alike.
fn small(pixmap: &resvg::tiny_skia::Pixmap) -> Vec<u8> {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let mut out = Vec::new();
    for by in (0..h).step_by(BLOCK) {
        for bx in (0..w).step_by(BLOCK) {
            let mut sum = [0u32; 4];
            let mut n = 0;
            for y in by..(by + BLOCK).min(h) {
                for x in bx..(bx + BLOCK).min(w) {
                    let p = pixmap.data()[(y * w + x) * 4..][..4].iter().map(|v| *v as u32);
                    sum.iter_mut().zip(p).for_each(|(s, v)| *s += v);
                    n += 1;
                }
            }
            out.extend(sum.iter().map(|s| (s / n.max(1)) as u8));
        }
    }
    out
}

/// What is wrong with a slide, as the score and the compiler count it, and how it looks from afar.
#[derive(Default, Clone, PartialEq)]
pub struct Faults {
    pub overlaps: usize,
    pub low_contrast: usize,
    pub off_page: usize,
    pub warnings: usize,
    /// The slide drawn small, as RGBA.
    look: Vec<u8>,
}

impl Faults {
    /// The score reads contrast on the finished page and the compiler as each text is drawn, so a text that stands out
    /// in one view and not in the other counts once: the two are added. A slide that looks different, as when
    /// something is drawn over what was meant to show, is worse too.
    pub fn worse_than(&self, o: &Faults) -> bool {
        self.overlaps > o.overlaps || self.off_page > o.off_page || self.low_contrast + self.warnings > o.low_contrast + o.warnings || self.look_distance(o) > 3.0
    }

    /// How far the two slides drawn small are from each other, as the mean difference of their channels, 0 to 255.
    pub fn look_distance(&self, o: &Faults) -> f64 {
        if self.look.len() != o.look.len() {
            return f64::MAX;
        }
        self.look.iter().zip(&o.look).map(|(x, y)| x.abs_diff(*y) as u64).sum::<u64>() as f64 / self.look.len().max(1) as f64
    }
}

/// The compiler and the score, as the emitter checks what it wrote.
struct Session {
    files: HashMap<String, Vec<u8>>,
    fonts: FontSet,
    brand_file: String,
}

impl Session {
    /// The brand library and a deck compiled; nothing when it has errors.
    fn compiled(&mut self, brand: &str, src: &str) -> Option<Compiled> {
        if self.files.get(&self.brand_file).is_none_or(|b| b != brand.as_bytes()) {
            self.files.insert(self.brand_file.clone(), brand.as_bytes().to_vec());
        }
        let c = compile(src, &self.files, &mut self.fonts);
        (!c.diagnostics.iter().any(|d| !d.warning)).then_some(c)
    }
}

impl emit::Host for Session {
    fn boxes(&mut self, brand: &str, src: &str) -> Option<HashMap<usize, (f32, f32, f32, f32)>> {
        let c = self.compiled(brand, src)?;
        // Outermost first, so the box kept for a line is the element's own rather than one it holds.
        c.pages.first().map(|p| p.outline().0.into_iter().rev().map(|p| (p.line, p.bounds)).collect())
    }

    fn faults(&mut self, brand: &str, src: &str) -> Option<Faults> {
        let c = self.compiled(brand, src)?;
        let report = crate::score::score(&c, &self.fonts);
        let s = report.slides.first()?;
        let look = small(&crate::png::pixmap(c.pages.first()?, &self.fonts, LOOK / c.pages.first()?.width).ok()?);
        Some(Faults { overlaps: s.overlaps, low_contrast: s.low_contrast, off_page: s.off_page, warnings: report.warnings, look })
    }

    fn draw(&mut self, name: &str, src: &str, w: f64, h: f64) -> Option<Vec<u8>> {
        let mut c = compile(src, &self.files, &mut self.fonts);
        if c.diagnostics.iter().any(|d| !d.warning) {
            return None;
        }
        let page = c.pages.first_mut()?;
        // The slide's own fill is the page the drawing was alone on.
        page.root.items.clear();
        let scale = 2.0f64.min(4096.0 / w.max(h)) as f32;
        let png = crate::png::page(page, &self.fonts, scale).ok()?;
        self.files.insert(name.to_string(), png.clone());
        Some(png)
    }
}

/// A .pptx as a Tela deck called `stem`.tela, using `stem`-brand.tela.
pub fn import(bytes: &[u8], stem: &str) -> Result<Imported, String> {
    import_with(bytes, stem, Options::default())
}

pub fn import_with(bytes: &[u8], stem: &str, options: Options) -> Result<Imported, String> {
    let package = read::Package::open(bytes)?;
    let deck = read::read(&package)?;
    let mut session = Session { files: deck.media.iter().cloned().collect(), fonts: FontSet::new(), brand_file: format!("{stem}-brand.tela") };
    let rounded = options.tidy.then(|| {
        let mut rounded = deck.clone();
        tidy::round(&mut rounded);
        rounded
    });
    let defaults = rounded.as_ref().and_then(tidy::defaults);
    let mut out = emit::emit(&deck, stem, &mut session, None, defaults.as_ref());
    if let Some(rounded) = &rounded {
        out = emit::emit(rounded, stem, &mut session, Some(&out), defaults.as_ref());
    }
    session.files.insert(session.brand_file.clone(), out.brand.clone().into_bytes());
    let mut losses = deck.losses;
    for l in out.losses {
        if !losses.contains(&l) {
            losses.push(l);
        }
    }
    let compiled = compile(&out.deck, &session.files, &mut session.fonts);
    let slides = deck.slides.len();
    let media = deck.media.into_iter().chain(out.media).collect();
    Ok(Imported { slides, deck: out.deck, brand: out.brand, media, losses, diagnostics: compiled.diagnostics })
}

/// Writes the deck, its library and its pictures into `folder`.
pub fn write(imported: &Imported, folder: &Path, stem: &str) -> Result<Vec<String>, String> {
    let put = |path: &Path, data: &[u8]| std::fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()));
    std::fs::create_dir_all(folder.join("media")).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut written = Vec::new();
    for (name, data) in [(format!("{stem}.tela"), imported.deck.as_bytes()), (format!("{stem}-brand.tela"), imported.brand.as_bytes())] {
        put(&folder.join(&name), data)?;
        written.push(name);
    }
    for (name, data) in &imported.media {
        put(&folder.join(name), data)?;
        written.push(name.clone());
    }
    Ok(written)
}

/// The report as text, one line per thing dropped or approximated and per warning of the compiler.
pub fn report_text(imported: &Imported, deck: &str) -> String {
    let mut out = String::new();
    for l in &imported.losses {
        let kind = if l.kind == LossKind::Dropped { "dropped" } else { "approximated" };
        let at = if l.slide == 0 { String::from("deck") } else { format!("slide {}", l.slide) };
        out.push_str(&format!("{at}: {kind}: {}: {}\n", l.what, l.detail));
    }
    for d in &imported.diagnostics {
        out.push_str(&format!("{deck}:{}: {}{}\n", d.line, if d.warning { "warning: " } else { "error: " }, d.message));
    }
    out
}

pub fn report_json(imported: &Imported) -> serde_json::Value {
    let losses: Vec<_> = imported
        .losses
        .iter()
        .map(|l| serde_json::json!({ "slide": l.slide, "kind": if l.kind == LossKind::Dropped { "dropped" } else { "approximated" }, "what": l.what, "detail": l.detail }))
        .collect();
    let diagnostics: Vec<_> = imported.diagnostics.iter().map(|d| serde_json::json!({ "line": d.line, "message": d.message, "warning": d.warning })).collect();
    serde_json::json!({ "slides": imported.slides, "losses": losses, "diagnostics": diagnostics })
}
