//! Pages to SVG for the live preview. Text keeps its font names: the page that shows it loads the same fonts.

use std::collections::BTreeSet;
use std::fmt::Write;

use cosmic_text::fontdb;

use crate::eval::{Paint, Rgba};
use crate::fonts::{Face, FontSet};
use crate::layout::{Cmd, Corners, Item, Node, Page, Stroke, TextRun};

type Box4 = (f32, f32, f32, f32);

/// `prefix` keeps the names of gradients and clips apart when several pages share one document.
/// The page as SVG; `href` gives the address of an image from its path as the deck wrote it.
pub fn page(p: &Page, fonts: &FontSet, prefix: &str, href: &dyn Fn(&str) -> String) -> String {
    let mut defs = String::new();
    let mut body = String::new();
    let mut n = 0;
    let mut own = BTreeSet::new();
    let mut w = Writer { fonts, prefix, href, defs: &mut defs, body: &mut body, n: &mut n, own: &mut own };
    w.node(&p.root);
    // The built-in fonts are declared once by the editor page; the deck's own fonts by the pages that use them.
    if !own.is_empty() {
        defs.push_str("<style>");
        for face in own.iter().filter_map(|id| fonts.faces.get(id)) {
            defs.push_str(&font_face(face));
        }
        defs.push_str("</style>");
    }
    let mut out = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}">"#, p.width, p.height);
    if !defs.is_empty() {
        let _ = write!(out, "<defs>{defs}</defs>");
    }
    out.push_str(&body);
    out.push_str("</svg>");
    out
}

/// A corner as the PDF draws it: circular, at most half the shorter side (SVG alone would make it elliptical).
fn corner(radius: f32, w: f32, h: f32) -> f32 {
    radius.min(w / 2.0).min(h / 2.0).max(0.0)
}

/// A box with rounded corners: a `rect` when they are all alike, else a path with one arc per corner.
fn rounded(x: f32, y: f32, w: f32, h: f32, radii: Corners, attrs: &str) -> String {
    if radii.iter().all(|r| *r == radii[0]) {
        let r = corner(radii[0], w, h);
        return format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}" ry="{r}"{attrs}/>"#);
    }
    let [tl, tr, br, bl] = radii.map(|r| corner(r, w, h));
    let arc = |r: f32, ex: f32, ey: f32| if r > 0.0 { format!(" A{r} {r} 0 0 1 {ex} {ey}") } else { String::new() };
    format!(
        r#"<path d="M{} {y} H{}{} V{}{} H{}{} V{}{} Z"{attrs}/>"#,
        x + tl,
        x + w - tr,
        arc(tr, x + w, y + tr),
        y + h - br,
        arc(br, x + w - br, y + h),
        x + bl,
        arc(bl, x, y + h - bl),
        y + tl,
        arc(tl, x + tl, y)
    )
}

/// The CSS that loads a face from the editor's server.
pub fn font_face(f: &Face) -> String {
    format!(
        r#"@font-face {{ font-family: "{}"; font-weight: {}; font-style: {}; src: url(/fonts/{}); }}"#,
        f.family.replace(['"', '<', '>', '\\'], ""),
        f.weight,
        if f.italic { "italic" } else { "normal" },
        f.file
    )
}

struct Writer<'a> {
    fonts: &'a FontSet,
    /// The faces of the deck's own fonts this page uses.
    own: &'a mut BTreeSet<fontdb::ID>,
    prefix: &'a str,
    href: &'a dyn Fn(&str) -> String,
    defs: &'a mut String,
    body: &'a mut String,
    /// Gradients and clips made so far: their ids.
    n: &'a mut usize,
}

impl Writer<'_> {
    /// An element's shapes, then what it holds: turned and cut as the element says.
    fn node(&mut self, nd: &Node) {
        let (x, y, w, h) = nd.bounds;
        if let Some(angle) = nd.rotate {
            let _ = write!(self.body, r#"<g transform="rotate({angle} {} {})">"#, x + w / 2.0, y + h / 2.0);
        }
        for i in &nd.items {
            self.item(i);
        }
        if let Some(radius) = nd.clip {
            let id = self.clip((x, y, w, h), radius);
            let _ = write!(self.body, r#"<g clip-path="url(#{id})">"#);
        }
        for c in &nd.children {
            self.node(c);
        }
        if nd.clip.is_some() {
            self.body.push_str("</g>");
        }
        if nd.rotate.is_some() {
            self.body.push_str("</g>");
        }
    }

    fn clip(&mut self, (x, y, w, h): Box4, radius: Corners) -> String {
        *self.n += 1;
        let id = format!("{}c{}", self.prefix, self.n);
        let _ = write!(self.defs, r#"<clipPath id="{id}">{}</clipPath>"#, rounded(x, y, w, h, radius, ""));
        id
    }

    fn item(&mut self, item: &Item) {
        let (defs, n, prefix) = (&mut *self.defs, &mut *self.n, self.prefix);
        match item {
            Item::Rect { x, y, w, h, radius, fill, stroke, opacity } => {
                let fill = paint(fill.as_ref(), (*x, *y, *w, *h), defs, n, prefix);
                let stroke = stroke_attr(stroke.as_ref(), (*x, *y, *w, *h), defs, n, prefix);
                let _ = write!(self.body, "{}", rounded(*x, *y, *w, *h, *radius, &format!(r#" fill="{fill}"{stroke}{}"#, opacity_attr(*opacity))));
            }
            Item::Ellipse { x, y, w, h, fill, stroke, opacity } => {
                let fill = paint(fill.as_ref(), (*x, *y, *w, *h), defs, n, prefix);
                let stroke = stroke_attr(stroke.as_ref(), (*x, *y, *w, *h), defs, n, prefix);
                let _ = write!(
                    self.body,
                    r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}" fill="{fill}"{stroke}{}/>"#,
                    x + w / 2.0,
                    y + h / 2.0,
                    w / 2.0,
                    h / 2.0,
                    opacity_attr(*opacity)
                );
            }
            Item::Path { cmds, fill, stroke, opacity, bbox } => {
                let fill = paint(fill.as_ref(), *bbox, defs, n, prefix);
                let stroke = stroke_attr(stroke.as_ref(), *bbox, defs, n, prefix);
                let _ = write!(self.body, r#"<path d="{}" fill="{fill}"{stroke}{}/>"#, path_data(cmds), opacity_attr(*opacity));
            }
            Item::Text(t) => {
                let Some(face) = self.fonts.faces.get(&t.face) else { return };
                if !face.built_in {
                    self.own.insert(t.face);
                }
                // Each character keeps the x the layout gave it, so the preview breaks and places text like the PDF.
                let _ = write!(
                    self.body,
                    r#"<text x="{}" y="{}" font-family="{}" font-weight="{}" font-style="{}" font-size="{}" fill="{}"{} xml:space="preserve">{}</text>"#,
                    char_positions(t).join(" "),
                    t.baseline,
                    escape(&face.family),
                    face.weight,
                    if face.italic { "italic" } else { "normal" },
                    t.size,
                    hex(t.color),
                    opacity_attr(t.opacity * alpha(t.color)),
                    escape(&t.text)
                );
            }
            Item::Image { bbox, draw: (x, y, w, h), radius, opacity, path, .. } => {
                let id = self.clip(*bbox, *radius);
                let _ = write!(
                    self.body,
                    r#"<image href="{}" x="{x}" y="{y}" width="{w}" height="{h}" preserveAspectRatio="none" clip-path="url(#{id})"{}/>"#,
                    escape(&(self.href)(path)),
                    opacity_attr(*opacity)
                );
            }
        }
    }
}

fn path_data(cmds: &[Cmd]) -> String {
    let mut d = String::new();
    for c in cmds {
        let _ = match c {
            Cmd::Move(x, y) => write!(d, "M{x:.2} {y:.2}"),
            Cmd::Line(x, y) => write!(d, "L{x:.2} {y:.2}"),
            Cmd::Cubic(a, b, c, e, x, y) => write!(d, "C{a:.2} {b:.2} {c:.2} {e:.2} {x:.2} {y:.2}"),
            Cmd::Close => write!(d, "Z"),
        };
    }
    d
}

/// One x per character: the glyph's x for the first character of its cluster, the next ones follow it.
fn char_positions(t: &TextRun) -> Vec<String> {
    t.text
        .char_indices()
        .map(|(i, _)| {
            let x = match t.glyphs.iter().find(|g| g.start <= i && i < g.end.max(g.start + 1)) {
                Some(g) if g.start == i => g.x,
                Some(g) => g.x + g.advance * (i - g.start) as f32 / (g.end - g.start).max(1) as f32,
                None => t.x,
            };
            format!("{x:.2}")
        })
        .collect()
}

/// Gradients are laid on the element's box in page coordinates, as the PDF does.
fn paint(p: Option<&Paint>, (x, y, w, h): Box4, defs: &mut String, n: &mut usize, prefix: &str) -> String {
    let stops = |defs: &mut String, stops: &[Rgba]| {
        for (i, c) in stops.iter().enumerate() {
            let off = i as f32 / (stops.len() - 1) as f32;
            let _ = write!(defs, r#"<stop offset="{off}" stop-color="{}" stop-opacity="{}"/>"#, hex(*c), alpha(*c));
        }
    };
    match p {
        None => String::from("none"),
        Some(Paint::Solid(c)) => {
            if c[3] == 255 {
                hex(*c)
            } else {
                format!("rgba({},{},{},{:.3})", c[0], c[1], c[2], alpha(*c))
            }
        }
        Some(Paint::Linear { angle, stops: s }) => {
            *n += 1;
            let (ux1, uy1, ux2, uy2) = gradient_line(*angle);
            let _ = write!(
                defs,
                r#"<linearGradient id="{prefix}g{n}" gradientUnits="userSpaceOnUse" x1="{}" y1="{}" x2="{}" y2="{}">"#,
                x + ux1 * w,
                y + uy1 * h,
                x + ux2 * w,
                y + uy2 * h
            );
            stops(defs, s);
            defs.push_str("</linearGradient>");
            format!("url(#{prefix}g{n})")
        }
        Some(Paint::Radial { stops: s }) => {
            *n += 1;
            let _ = write!(defs, r#"<radialGradient id="{prefix}g{n}" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" gradientTransform="matrix({} 0 0 {} {} {})">"#, w / 2.0, h / 2.0, x + w / 2.0, y + h / 2.0);
            stops(defs, s);
            defs.push_str("</radialGradient>");
            format!("url(#{prefix}g{n})")
        }
    }
}

/// The gradient axis in the unit box, for an angle measured like CSS: 0 points up, 90 right.
pub fn gradient_line(angle: f32) -> (f32, f32, f32, f32) {
    let r = angle.to_radians();
    let (dx, dy) = (r.sin() / 2.0, -r.cos() / 2.0);
    (0.5 - dx, 0.5 - dy, 0.5 + dx, 0.5 + dy)
}

/// Round joins and ends on every shape, as in the PDF.
fn stroke_attr(s: Option<&Stroke>, bbox: Box4, defs: &mut String, n: &mut usize, prefix: &str) -> String {
    s.map(|s| {
        let dash = s.dash.map(|(a, b)| format!(r#" stroke-dasharray="{a} {b}""#)).unwrap_or_default();
        format!(r#" stroke="{}" stroke-width="{}" stroke-linejoin="round" stroke-linecap="round"{dash}"#, paint(Some(&s.paint), bbox, defs, n, prefix), s.width)
    })
    .unwrap_or_default()
}

fn opacity_attr(o: f32) -> String {
    if o >= 1.0 { String::new() } else { format!(r#" opacity="{o:.3}""#) }
}

pub(crate) fn hex(c: Rgba) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

fn alpha(c: Rgba) -> f32 {
    c[3] as f32 / 255.0
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn svg(src: &str) -> String {
        let mut fonts = FontSet::new();
        let c = crate::compile(src, &HashMap::<String, String>::new(), &mut fonts);
        assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
        page(&c.pages[0], &fonts, "", &|p| p.to_string())
    }

    #[test]
    fn a_page_with_text_and_a_gradient() {
        let s = svg("slide fill gradient(90, #000, #fff)\n  text \"A & B\" weight bold color #fff\n");
        assert!(s.contains("<linearGradient"));
        assert!(s.contains(r#"font-family="Inter" font-weight="700""#), "{s}");
        assert!(s.contains("A &amp; B"));
    }

    #[test]
    fn two_pages_on_one_screen_do_not_share_gradient_names() {
        let mut fonts = FontSet::new();
        let c = crate::compile("slide fill gradient(#000, #fff)\nslide fill gradient(#f00, #00f)\n", &HashMap::<String, String>::new(), &mut fonts);
        let (a, b) = (page(&c.pages[0], &fonts, "s0-", &|p| p.to_string()), page(&c.pages[1], &fonts, "s1-", &|p| p.to_string()));
        assert!(a.contains(r#"id="s0-g1""#) && a.contains("url(#s0-g1)"), "{a}");
        assert!(b.contains(r#"id="s1-g1""#), "{b}");
    }

    #[test]
    fn an_image_is_linked_and_cut_to_its_box() {
        let mut fonts = FontSet::new();
        let files: HashMap<String, Vec<u8>> = HashMap::from([("wide.png".to_string(), include_bytes!("testdata/wide.png").to_vec())]);
        let c = crate::compile("slide
  image \"wide.png\" w 100 h 100 radius 10
", &files, &mut fonts);
        assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
        let s = page(&c.pages[0], &fonts, "p-", &|path| format!("/file?path={path}"));
        assert!(s.contains(r#"href="/file?path=wide.png""#) && s.contains(r#"clip-path="url(#p-c1)""#), "{s}");
    }

    #[test]
    fn a_font_from_the_deck_is_used_drawn_and_kept_to_its_deck() {
        let mut fonts = FontSet::new();
        let files: HashMap<String, Vec<u8>> = HashMap::from([
            ("brand/Test.ttf".to_string(), include_bytes!("testdata/tela-test.ttf").to_vec()),
            ("brand/broken.ttf".to_string(), b"not a font".to_vec()),
        ]);
        let c = crate::compile("use \"brand/Test.ttf\"\nslide\n  text \"Hello\" font \"Tela Test\"\n  text \"World\"\n", &files, &mut fonts);
        assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
        let s = page(&c.pages[0], &fonts, "", &|p| p.to_string());
        let face = fonts.faces.values().find(|f| f.family == "Tela Test").expect("the deck's font is loaded");
        assert!(s.contains(&format!(r#"@font-face {{ font-family: "Tela Test"; font-weight: 400; font-style: normal; src: url(/fonts/{}); }}"#, face.file)), "{s}");
        assert_eq!(s.matches("@font-face").count(), 1, "the built-in fonts come from the page itself: {s}");
        assert!(crate::pdf::document(&c.pages, &fonts).is_ok());
        let again = crate::compile("use \"brand/Test.ttf\"\nslide\n  text \"Hello\" font \"Tela Test\"\n", &files, &mut fonts);
        assert!(again.diagnostics.is_empty());
        assert_eq!(fonts.faces.values().filter(|f| f.family == "Tela Test").count(), 1, "a font is loaded once");
        let other = crate::compile("slide\n  text \"Hello\" font \"Tela Test\"\n", &files, &mut fonts);
        assert!(other.diagnostics[0].message.contains("no font named \"Tela Test\""), "another deck must use it too: {:?}", other.diagnostics);
        let broken = crate::compile("use \"brand/broken.ttf\"\n", &files, &mut fonts);
        assert!(broken.diagnostics[0].message.contains("not a font"), "{:?}", broken.diagnostics);
    }

    #[test]
    fn a_dashed_stroke_keeps_its_dashes_in_the_preview_and_the_pdf() {
        let mut fonts = FontSet::new();
        let c = crate::compile("slide\n  line w 400 stroke #000000 2 dash 8 6\n  rect w 100 h 100 stroke #000000 dash 0 10\n  poly [[0, 0], [1, 1]] w 100 h 100 dash 12\n", &HashMap::<String, String>::new(), &mut fonts);
        assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
        let s = page(&c.pages[0], &fonts, "", &|p| p.to_string());
        assert!(s.contains(r#"stroke-dasharray="8 6""#) && s.contains(r#"stroke-dasharray="0 10""#) && s.contains(r#"stroke-dasharray="12 12""#), "{s}");
        assert!(crate::pdf::document(&c.pages, &fonts).is_ok());
        let d = crate::compile("slide\n  line w 10 dash 4 0\n", &HashMap::<String, String>::new(), &mut fonts).diagnostics;
        assert!(d.len() == 1 && d[0].message.contains("dash"), "{d:?}");
    }

    #[test]
    fn each_corner_can_have_its_own_radius() {
        let mut fonts = FontSet::new();
        let c = crate::compile("slide\n  rect w 200 h 100 radius 40 40 0 0 fill #000\n  stack w 200 h 100 clip radius 0 30\n    rect fill #f00\n", &HashMap::<String, String>::new(), &mut fonts);
        assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
        let s = page(&c.pages[0], &fonts, "", &|p| p.to_string());
        assert!(s.contains(r##"<path d="M40 0 H160 A40 40 0 0 1 200 40 V100 H0 V40 A40 40 0 0 1 40 0 Z" fill="#000000""##), "{s}");
        assert!(s.contains("<clipPath") && s.matches("A30 30").count() == 2, "two corners of 30 cut the stack: {s}");
        assert!(crate::pdf::document(&c.pages, &fonts).is_ok());
    }

    #[test]
    fn corners_are_rounded_as_in_the_pdf() {
        let s = svg("slide\n  rect w 100 h 20 radius 999 fill #000\n");
        assert!(s.contains(r#"width="100" height="20" rx="10" ry="10""#), "{s}");
    }

    #[test]
    fn two_files_of_one_family_each_draw_their_own_deck() {
        let mut fonts = FontSet::new();
        let one: &[u8] = include_bytes!("testdata/tela-test.ttf");
        let two: &[u8] = include_bytes!("testdata/tela-test-2.ttf");
        let files: HashMap<String, Vec<u8>> = HashMap::from([("a/Test.ttf".to_string(), one.to_vec()), ("b/Test.ttf".to_string(), two.to_vec())]);
        let drawn_with = |fonts: &mut FontSet, path: &str| {
            let c = crate::compile(&format!("use \"{path}\"\nslide\n  text \"Hello\" font \"Tela Test\"\n"), &files, fonts);
            assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
            let Some(Item::Text(t)) = c.pages[0].root.children[0].items.first() else { panic!("a text") };
            (*fonts.faces[&t.face].data).as_ref().len()
        };
        assert_eq!(drawn_with(&mut fonts, "a/Test.ttf"), one.len());
        assert_eq!(drawn_with(&mut fonts, "b/Test.ttf"), two.len(), "the second deck draws with its own file");
        assert_eq!(drawn_with(&mut fonts, "a/Test.ttf"), one.len(), "and the first one again with its own");
        assert_eq!(fonts.faces.values().filter(|f| f.family == "Tela Test").count(), 1, "one version at a time");
        let inter: HashMap<String, Vec<u8>> = HashMap::from([("Inter.ttf".to_string(), include_bytes!("../fonts/Inter-Regular.ttf").to_vec())]);
        let c = crate::compile("use \"Inter.ttf\"\nslide\n  text \"Hi\"\n", &inter, &mut fonts);
        assert!(c.diagnostics.len() == 1 && c.diagnostics[0].warning && c.diagnostics[0].message.contains("built in"), "{:?}", c.diagnostics);
    }

    #[test]
    fn groups_open_and_close_in_pairs() {
        let s = svg("slide\n  stack w 400 h 300 clip radius 20 rotate 8 fill radial(#fff, #000) shadow 30\n    poly series([1, 3, 2]) smooth area fill #f00 stroke #000 3\n    arc w 100 h 100 from 0 to 270 thick 20 fill #0f0\n");
        assert_eq!(s.matches("<g ").count(), s.matches("</g>").count());
        assert!(s.contains("<radialGradient") && s.contains("<clipPath"));
        assert_eq!(s.matches("<path ").count(), 3, "the area, its line and the arc");
    }
}
