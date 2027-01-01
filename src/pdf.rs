//! Pages to PDF with krilla. Glyphs are drawn where the layout placed them, so the PDF matches the preview.

use std::collections::HashMap;
use std::sync::Arc;

use cosmic_text::fontdb;
use krilla::color::rgb;
use krilla::geom::{Path, PathBuilder, Point, Size, Transform};
use krilla::image::Image;
use krilla::Data;
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, LineCap, LineJoin, LinearGradient, RadialGradient, SpreadMethod, Stop, Stroke, StrokeDash};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph};
use krilla::Document;

use crate::eval::{Paint, Rgba};
use crate::fonts::FontSet;
use crate::layout::{Cmd, Item, Node, Page};
use crate::svg::gradient_line;

/// A 1920 × 1080 slide becomes a 13.33 × 7.5 inch page, the size of a widescreen presentation.
const POINTS_PER_PIXEL: f32 = 0.5;

pub fn document(pages: &[Page], fonts: &FontSet) -> Result<Vec<u8>, String> {
    let mut doc = Document::new();
    let mut cache = Cache::default();
    for p in pages {
        let settings = PageSettings::from_wh(p.width * POINTS_PER_PIXEL, p.height * POINTS_PER_PIXEL).ok_or("the page has no size")?;
        let mut page = doc.start_page_with(settings);
        let mut s = page.surface();
        s.push_transform(&Transform::from_scale(POINTS_PER_PIXEL, POINTS_PER_PIXEL));
        node(&mut s, &p.root, fonts, &mut cache)?;
        s.pop();
        s.finish();
        page.finish();
    }
    doc.finish().map_err(|e| format!("{e:?}"))
}

/// Each slide at the top of a portrait page, and under it what the speaker says over it: to read before the talk, or
/// to print.
pub fn notes_document(pages: &[Page], fonts: &mut FontSet) -> Result<Vec<u8>, String> {
    let mut doc = Document::new();
    let mut cache = Cache::default();
    for (i, p) in pages.iter().enumerate() {
        let (w, h) = (p.width, (p.width * std::f32::consts::SQRT_2).round());
        let margin = (w * 0.06).round();
        let scale = (w - 2.0 * margin) / w;
        let top = margin + p.height * scale + margin * 0.6;
        let said = notes_words(p, i + 1, pages.len(), w - 2.0 * margin, h - top - margin, fonts);
        let settings = PageSettings::from_wh(w * POINTS_PER_PIXEL, h * POINTS_PER_PIXEL).ok_or("the page has no size")?;
        let mut page = doc.start_page_with(settings);
        let mut s = page.surface();
        s.push_transform(&Transform::from_scale(POINTS_PER_PIXEL, POINTS_PER_PIXEL));
        let white = Paint::Solid([255, 255, 255, 255]);
        if let Some(path) = rounded_rect(0.0, 0.0, w, h, [0.0; 4]) {
            shape(&mut s, &path, Some(&white), None, 1.0, (0.0, 0.0, w, h));
        }
        s.push_transform(&Transform::from_row(scale, 0.0, 0.0, scale, margin, margin));
        let slide = rounded_rect(0.0, 0.0, p.width, p.height, [0.0; 4]).ok_or("the slide has no size")?;
        s.push_clip_path(&slide, &FillRule::NonZero);
        node(&mut s, &p.root, fonts, &mut cache)?;
        s.pop();
        s.pop();
        let edge = crate::layout::Stroke { paint: Paint::Solid([203, 200, 189, 255]), width: 2.0, dash: None };
        if let Some(path) = rounded_rect(margin, margin, p.width * scale, p.height * scale, [0.0; 4]) {
            shape(&mut s, &path, None, Some(&edge), 1.0, (margin, margin, p.width * scale, p.height * scale));
        }
        s.push_transform(&Transform::from_translate(margin, top));
        node(&mut s, &said.root, fonts, &mut cache)?;
        s.pop();
        s.pop();
        s.finish();
        page.finish();
    }
    doc.finish().map_err(|e| format!("{e:?}"))
}

/// The slide's number and its notes, laid out by the compiler in `width` × `height`, as large as fits.
pub fn notes_words(page: &Page, number: usize, count: usize, width: f32, height: f32, fonts: &mut FontSet) -> Page {
    let quoted: Vec<String> = page.notes.iter().map(|n| crate::syntax::quote(n)).collect();
    let mut deck = |size: f32| {
        let mut src = format!("deck page {width} {height} fill #FFFFFF color #17171B font \"Inter\"\nslide gap {}\n  text \"{number} / {count}\" size {} color #5F5D56 figures tabular\n", size * 0.7, size * 0.7);
        for q in &quoted {
            src.push_str(&format!("  text {q} size {size} leading 1.45\n"));
        }
        crate::compile(&src, &std::collections::HashMap::<String, Vec<u8>>::new(), fonts)
    };
    let sizes = [36.0, 32.0, 28.0, 24.0, 20.0, 16.0];
    let fitted = sizes.iter().map(|s| deck(*s)).find(|c| c.diagnostics.is_empty());
    let mut c = fitted.unwrap_or_else(|| deck(sizes[sizes.len() - 1]));
    c.pages.swap_remove(0)
}

/// Fonts and images read once for the whole document.
#[derive(Default)]
struct Cache {
    fonts: HashMap<fontdb::ID, Font>,
    images: HashMap<String, Image>,
}

/// An element's shapes, then what it holds: turned and cut as the element says.
fn node(s: &mut Surface, n: &Node, fonts: &FontSet, cache: &mut Cache) -> Result<(), String> {
    let (x, y, w, h) = n.bounds;
    if let Some(angle) = n.rotate {
        s.push_transform(&Transform::from_rotate_at(angle, x + w / 2.0, y + h / 2.0));
    }
    for item in &n.items {
        draw(s, item, fonts, cache)?;
    }
    if let Some(radius) = n.clip {
        match rounded_rect(x, y, w, h, radius) {
            Some(path) => s.push_clip_path(&path, &FillRule::NonZero),
            // An empty box hides what it holds.
            None => s.push_opacity(NormalizedF32::ZERO),
        }
    }
    for c in &n.children {
        node(s, c, fonts, cache)?;
    }
    if n.clip.is_some() {
        s.pop();
    }
    if n.rotate.is_some() {
        s.pop();
    }
    Ok(())
}

fn draw(s: &mut Surface, item: &Item, fonts: &FontSet, cache: &mut Cache) -> Result<(), String> {
    match item {
        Item::Image { bbox: (x, y, w, h), draw: (dx, dy, dw, dh), radius, opacity, path, data } => {
            let image = match cache.images.get(path) {
                Some(i) => i.clone(),
                None => {
                    let bytes: Data = Arc::new(data.0.to_vec()).into();
                    let i = match imagesize::image_type(&data.0) {
                        Ok(imagesize::ImageType::Png) => Image::from_png(bytes, true),
                        Ok(imagesize::ImageType::Jpeg) => Image::from_jpeg(bytes, true),
                        Ok(imagesize::ImageType::Webp) => Image::from_webp(bytes, true),
                        _ => Err(String::from("not a PNG, JPEG or WebP image")),
                    }
                    .map_err(|e| format!("\"{path}\": {e}"))?;
                    cache.images.insert(path.clone(), i.clone());
                    i
                }
            };
            let (Some(clip), Some(size)) = (rounded_rect(*x, *y, *w, *h, *radius), Size::from_wh(*dw, *dh)) else { return Ok(()) };
            s.push_clip_path(&clip, &FillRule::NonZero);
            s.push_opacity(norm(*opacity));
            s.push_transform(&Transform::from_translate(*dx, *dy));
            s.draw_image(image, size);
            s.pop();
            s.pop();
            s.pop();
        }
        Item::Rect { x, y, w, h, radius, fill, stroke, opacity } => {
            if let Some(path) = rounded_rect(*x, *y, *w, *h, *radius) {
                shape(s, &path, fill.as_ref(), stroke.as_ref(), *opacity, (*x, *y, *w, *h));
            }
        }
        Item::Ellipse { x, y, w, h, fill, stroke, opacity } => {
            if let Some(path) = ellipse(*x, *y, *w, *h) {
                shape(s, &path, fill.as_ref(), stroke.as_ref(), *opacity, (*x, *y, *w, *h));
            }
        }
        Item::Path { cmds, fill, stroke, opacity, bbox } => {
            let mut pb = PathBuilder::new();
            for c in cmds {
                match *c {
                    Cmd::Move(x, y) => pb.move_to(x, y),
                    Cmd::Line(x, y) => pb.line_to(x, y),
                    Cmd::Cubic(a, b, c, d, x, y) => pb.cubic_to(a, b, c, d, x, y),
                    Cmd::Close => pb.close(),
                }
            }
            if let Some(path) = pb.finish() {
                shape(s, &path, fill.as_ref(), stroke.as_ref(), *opacity, *bbox);
            }
        }
        Item::Text(t) => {
            let font = match cache.fonts.get(&t.face) {
                Some(f) => f.clone(),
                None => {
                    let face = fonts.faces.get(&t.face).ok_or("a glyph from an unknown font")?;
                    let f = Font::new(face.data.clone().into(), face.index).ok_or_else(|| format!("cannot read the font {}", face.file))?;
                    cache.fonts.insert(t.face, f.clone());
                    f
                }
            };
            let glyphs: Vec<KrillaGlyph> = t
                .glyphs
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    let advance = t.glyphs.get(i + 1).map_or(g.advance, |next| next.x - g.x);
                    KrillaGlyph::new(GlyphId::new(u32::from(g.id)), advance / t.size, 0.0, 0.0, 0.0, g.start..g.end, None)
                })
                .collect();
            s.set_stroke(None);
            s.set_fill(Some(Fill { paint: rgb_of(t.color).into(), opacity: norm(alpha(t.color) * t.opacity), rule: Default::default() }));
            let start = t.glyphs.first().map_or(t.x, |g| g.x);
            s.draw_glyphs(Point::from_xy(start, t.baseline), &glyphs, font, &t.text, t.size, false);
        }
    }
    Ok(())
}

fn shape(s: &mut Surface, path: &Path, fill: Option<&Paint>, stroke: Option<&crate::layout::Stroke>, opacity: f32, bbox: (f32, f32, f32, f32)) {
    // A fill and a stroke fade together, as the preview's `opacity` does: faded one by one, they would darken where
    // they overlap.
    let together = opacity < 1.0 && fill.is_some() && stroke.is_some();
    if together {
        s.push_opacity(norm(opacity));
    }
    let opacity = if together { 1.0 } else { opacity };
    s.set_fill(fill.map(|p| {
        let (paint, opacity) = ink(p, opacity, bbox);
        Fill { paint, opacity, rule: Default::default() }
    }));
    s.set_stroke(stroke.map(|st| {
        let (paint, opacity) = ink(&st.paint, opacity, bbox);
        let dash = st.dash.map(|(a, b)| StrokeDash { array: vec![a, b], offset: 0.0 });
        Stroke { paint, width: st.width, opacity, line_cap: LineCap::Round, line_join: LineJoin::Round, dash, ..Default::default() }
    }));
    s.draw_path(path);
    s.set_fill(None);
    s.set_stroke(None);
    if together {
        s.pop();
    }
}

/// A Tela paint as a krilla paint and its opacity; gradients span the element's box.
fn ink(p: &Paint, opacity: f32, (x, y, w, h): (f32, f32, f32, f32)) -> (krilla::paint::Paint, NormalizedF32) {
    let stops = |stops: &[Rgba]| {
        let n = stops.len().max(2) - 1;
        stops.iter().enumerate().map(|(i, c)| Stop { offset: norm(i as f32 / n as f32), color: rgb_of(*c).into(), opacity: norm(alpha(*c)) }).collect()
    };
    match p {
        Paint::Solid(c) => (rgb_of(*c).into(), norm(alpha(*c) * opacity)),
        Paint::Linear { angle, stops: s } => {
            let (ux1, uy1, ux2, uy2) = gradient_line(*angle);
            let lg = LinearGradient {
                x1: x + ux1 * w,
                y1: y + uy1 * h,
                x2: x + ux2 * w,
                y2: y + uy2 * h,
                transform: Transform::identity(),
                spread_method: SpreadMethod::Pad,
                stops: stops(s),
                anti_alias: true,
            };
            (lg.into(), norm(opacity))
        }
        Paint::Radial { stops: s } => {
            let rg = RadialGradient {
                fx: 0.0,
                fy: 0.0,
                fr: 0.0,
                cx: 0.0,
                cy: 0.0,
                cr: 1.0,
                transform: Transform::from_row(w / 2.0, 0.0, 0.0, h / 2.0, x + w / 2.0, y + h / 2.0),
                spread_method: SpreadMethod::Pad,
                stops: stops(s),
                anti_alias: true,
            };
            (rg.into(), norm(opacity))
        }
    }
}

/// Bézier handle length for a quarter circle.
const K: f32 = 0.552_284_8;

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, radii: crate::layout::Corners) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let fit = |r: f32| r.max(0.0).min(w / 2.0).min(h / 2.0);
    if radii.iter().any(|r| *r != radii[0]) {
        let [tl, tr, br, bl] = radii.map(fit);
        let mut pb = PathBuilder::new();
        pb.move_to(x + tl, y);
        pb.line_to(x + w - tr, y);
        pb.cubic_to(x + w - tr + tr * K, y, x + w, y + tr - tr * K, x + w, y + tr);
        pb.line_to(x + w, y + h - br);
        pb.cubic_to(x + w, y + h - br + br * K, x + w - br + br * K, y + h, x + w - br, y + h);
        pb.line_to(x + bl, y + h);
        pb.cubic_to(x + bl - bl * K, y + h, x, y + h - bl + bl * K, x, y + h - bl);
        pb.line_to(x, y + tl);
        pb.cubic_to(x, y + tl - tl * K, x + tl - tl * K, y, x + tl, y);
        pb.close();
        return pb.finish();
    }
    let r = fit(radii[0]);
    let mut pb = PathBuilder::new();
    let c = r * K;
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + c, y, x + w, y + r - c, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + c, x + w - r + c, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - c, y + h, x, y + h - r + c, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - c, x + r - c, y, x + r, y);
    pb.close();
    pb.finish()
}

fn ellipse(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let (rx, ry) = (w / 2.0, h / 2.0);
    let (cx, cy) = (x + rx, y + ry);
    let (kx, ky) = (rx * K, ry * K);
    let mut pb = PathBuilder::new();
    pb.move_to(cx + rx, cy);
    pb.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
    pb.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
    pb.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
    pb.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
    pb.close();
    pb.finish()
}

fn rgb_of(c: Rgba) -> rgb::Color {
    rgb::Color::new(c[0], c[1], c[2])
}

fn alpha(c: Rgba) -> f32 {
    c[3] as f32 / 255.0
}

fn norm(v: f32) -> NormalizedF32 {
    NormalizedF32::new(v.clamp(0.0, 1.0)).expect("clamped to 0..1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_two_page_pdf() {
        let mut fonts = FontSet::new();
        let src = "slide fill gradient(#000, #333)\n  text \"Hello\" color #fff\n  rect w 100 h 100 radius 20 fill #f00\nslide\n  ellipse w 50 h 50 fill #00f\n  line w 200\n";
        let c = crate::compile(src, &std::collections::HashMap::<String, String>::new(), &mut fonts);
        assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
        let pdf = document(&c.pages, &fonts).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        assert!(pdf[pdf.len() - 16..].windows(5).any(|w| w == b"%%EOF"));
    }

    #[test]
    fn a_translucent_shape_with_fill_and_stroke_fades_as_one() {
        let mut fonts = FontSet::new();
        let pdf = |src: &str, fonts: &mut FontSet| {
            let c = crate::compile(src, &std::collections::HashMap::<String, String>::new(), fonts);
            assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
            document(&c.pages, fonts).unwrap()
        };
        let group = |p: &[u8]| p.windows(13).any(|w| w == b"/Transparency");
        assert!(group(&pdf("slide
  rect w 100 h 100 fill #FF0000 stroke #0000FF 20 opacity 0.5
", &mut fonts)), "one group, as in the preview");
        assert!(!group(&pdf("slide
  rect w 100 h 100 fill #FF0000 opacity 0.5
", &mut fonts)), "a fill alone needs none");
    }

    fn words(n: &Node) -> String {
        let own = n.items.iter().filter_map(|i| if let Item::Text(t) = i { Some(t.text.clone()) } else { None });
        own.chain(n.children.iter().map(words)).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_notes_page_holds_the_slide_and_what_the_speaker_says() {
        let mut fonts = FontSet::new();
        let c = crate::compile("slide\n  notes \"Open with the number.\"\n  notes \"Then {2} reasons.\"\n  text \"40\"\nslide\n  text \"b\"\n", &std::collections::HashMap::<String, String>::new(), &mut fonts);
        assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
        let page = notes_words(&c.pages[0], 1, 2, 1680.0, 1000.0, &mut fonts);
        let said = words(&page.root);
        assert!(said.contains("1 / 2") && said.contains("Open with the number.") && said.contains("Then 2 reasons."), "{said}");
        let long = Page { notes: vec!["A sentence the speaker says, long enough to take its room. ".repeat(12); 6], ..c.pages[0].clone() };
        let fitted = notes_words(&long, 1, 1, 1680.0, 1000.0, &mut fonts);
        let bottom = |n: &Node| n.children.iter().map(|c| c.bounds.1 + c.bounds.3).fold(0.0, f32::max);
        assert!(bottom(&fitted.root) <= 1000.0, "long notes are set smaller to fit their page: {}", bottom(&fitted.root));

        let pdf = notes_document(&c.pages, &mut fonts).unwrap();
        assert_eq!(pdf.windows(10).filter(|w| w == b"/Type/Page").count() - pdf.windows(11).filter(|w| w == b"/Type/Pages").count(), 2, "a page for each slide");
    }

    #[test]
    fn png_and_jpeg_images_go_into_the_pdf() {
        let mut fonts = FontSet::new();
        let files = std::collections::HashMap::from([("wide.png".to_string(), include_bytes!("testdata/wide.png").to_vec()), ("tall.jpg".to_string(), include_bytes!("testdata/tall.jpg").to_vec())]);
        let c = crate::compile("slide\n  image \"wide.png\" w 100 h 100 radius 10 opacity 0.5\n  image \"tall.jpg\" w 100 fit contain\n", &files, &mut fonts);
        assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
        let pdf = document(&c.pages, &fonts).unwrap();
        assert_eq!(pdf.windows(14).filter(|w| w == b"/Subtype/Image").count(), 2, "two image objects");
    }
}
