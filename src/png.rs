//! A page as a PNG: the preview's SVG drawn by resvg with the compiler's own fonts, so the picture is what the editor
//! shows, the same on every machine.

use std::collections::HashMap;
use std::sync::Arc;

use resvg::{tiny_skia, usvg};

use crate::fonts::FontSet;
use crate::layout::{Item, Node, Page};

/// `scale` 1 draws one pixel per pixel of the page.
pub fn page(p: &Page, fonts: &FontSet, scale: f32) -> Result<Vec<u8>, String> {
    pixmap(p, fonts, scale)?.encode_png().map_err(|e| e.to_string())
}

/// Every page on one picture, four to a row in reading order, on grey so that white and black slides keep their edges.
pub fn sheet(pages: &[Page], fonts: &FontSet, scale: f32) -> Result<Vec<u8>, String> {
    const COLUMNS: usize = 4;
    const GAP: u32 = 8;
    let drawn = pages.iter().map(|p| pixmap(p, fonts, scale)).collect::<Result<Vec<_>, _>>()?;
    let (cell_w, cell_h) = drawn.iter().fold((0, 0), |(w, h), p| (w.max(p.width()), h.max(p.height())));
    let (cols, rows) = (drawn.len().min(COLUMNS) as u32, drawn.len().div_ceil(COLUMNS) as u32);
    let (w, h) = (cols * (cell_w + GAP) + GAP, rows * (cell_h + GAP) + GAP);
    let mut out = tiny_skia::Pixmap::new(w, h).ok_or_else(|| format!("a sheet of {w} × {h} pixels cannot be drawn"))?;
    out.fill(tiny_skia::Color::from_rgba8(128, 128, 128, 255));
    for (i, p) in drawn.iter().enumerate() {
        let (col, row) = ((i % COLUMNS) as u32, (i / COLUMNS) as u32);
        let (x, y) = (GAP + col * (cell_w + GAP), GAP + row * (cell_h + GAP));
        out.draw_pixmap(x as i32, y as i32, p.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
    }
    out.encode_png().map_err(|e| e.to_string())
}

pub fn pixmap(p: &Page, fonts: &FontSet, scale: f32) -> Result<tiny_skia::Pixmap, String> {
    let mut pictures = HashMap::new();
    collect(&p.root, &mut pictures);
    let svg = crate::svg::page(p, fonts, "", &|path| path.to_string());
    let options = usvg::Options {
        fontdb: Arc::new(fonts.system.db().clone()),
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(move |href, _| pictures.get(href).cloned()),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(&svg, &options).map_err(|e| format!("the page cannot be drawn: {e}"))?;
    let (w, h) = ((p.width * scale).round() as u32, (p.height * scale).round() as u32);
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or_else(|| format!("a page of {w} × {h} pixels cannot be drawn"))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Ok(pixmap)
}

/// The pictures of a page by the path the deck wrote, as the SVG links them.
fn collect(n: &Node, out: &mut HashMap<String, usvg::ImageKind>) {
    for item in &n.items {
        if let Item::Image { path, data, .. } = item {
            let bytes = Arc::new(data.0.to_vec());
            let kind = match &data.0[..] {
                [0x89, b'P', b'N', b'G', ..] => usvg::ImageKind::PNG(bytes),
                [0xFF, 0xD8, ..] => usvg::ImageKind::JPEG(bytes),
                _ => usvg::ImageKind::WEBP(bytes),
            };
            out.insert(path.clone(), kind);
        }
    }
    n.children.iter().for_each(|c| collect(c, out));
}
