//! One slide: the page's tree of shapes as a shape tree, in drawing order.

use std::fmt::Write as _;

use super::text::{self, Faces};
use super::{emu, esc, hex, rel, Media, Options, Rel, NS_A, NS_P, NS_R, XML};
use crate::eval::{Paint, Picture, Rgba, TextAlign};
use crate::layout::{Cmd, Corners, Item, Node, Page, Piece, ShadowInfo, Stroke, TextBlock, TextLine, TextRun};
use crate::Diagnostic;

type Box4 = (f32, f32, f32, f32);

mod clip;
mod real;

struct Slide<'a, 'f> {
    opts: &'a Options,
    media: &'a mut Media,
    /// The pictures this slide uses: relationships from rId2 on.
    rels: Vec<Rel>,
    faces: &'a mut Faces<'f>,
    warnings: Vec<Diagnostic>,
    out: String,
    /// The next shape id; 1 is the tree itself.
    next: u32,
    /// How many turned groups the shapes being written are in: a table cannot be turned.
    turned: usize,
    /// The clips that cut the pictures and rectangles written inside them: the box and its corners.
    clips: Vec<(Box4, Corners)>,
    /// What the first shape that covers the slide is made of, once it has become the slide's background.
    background: Option<String>,
    page: (f32, f32),
}

/// A slide: its XML, the relationships to its pictures, and what could not be written as the page has it.
pub(super) struct Drawn {
    pub(super) xml: String,
    pub(super) rels: Vec<Rel>,
    pub(super) warnings: Vec<Diagnostic>,
}

pub(super) fn xml(page: &Page, faces: &mut Faces, opts: &Options, media: &mut Media) -> Result<Drawn, String> {
    let mut s = Slide { opts, media, rels: Vec::new(), faces, warnings: Vec::new(), out: String::new(), next: 2, turned: 0, clips: Vec::new(), background: None, page: (page.width, page.height) };
    s.node(&page.root, true)?;
    let background = s.background.map(|f| format!("<p:bg><p:bgPr>{f}<a:effectLst/></p:bgPr></p:bg>")).unwrap_or_default();
    let xml = format!(
        r#"{XML}<p:sld xmlns:a="{NS_A}" xmlns:r="{NS_R}" xmlns:p="{NS_P}"><p:cSld>{background}<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#,
        s.out
    );
    Ok(Drawn { xml, rels: s.rels, warnings: s.warnings })
}

/// A colour with the opacity of its alpha and of the element it belongs to.
pub(super) fn color(c: Rgba, opacity: f32) -> String {
    let alpha = c[3] as f32 / 255.0 * opacity;
    if alpha >= 0.999 { format!(r#"<a:srgbClr val="{}"/>"#, hex(c)) } else { format!(r#"<a:srgbClr val="{}"><a:alpha val="{}"/></a:srgbClr>"#, hex(c), (alpha * 100_000.0).round() as u32) }
}

/// A gradient stop, `at` from 0 to 1 along the gradient.
fn stop(at: f32, c: Rgba, opacity: f32) -> String {
    format!(r#"<a:gs pos="{}">{}</a:gs>"#, (at * 100_000.0).round() as i32, color(c, opacity))
}

/// A paint over a box of `w` x `h` pixels. Tela's linear gradient runs along the vector (sin a * w, -cos a * h) from the
/// point that far before the middle to the one that far after it, and stays flat beyond; PowerPoint's, at the same
/// angle, runs from one corner's projection to the other's. The stops are moved to where Tela has them and the ends
/// padded with the end colours.
fn fill(paint: Option<&Paint>, (w, h): (f32, f32), opacity: f32) -> String {
    match paint {
        None => String::from("<a:noFill/>"),
        Some(Paint::Solid(c)) => format!("<a:solidFill>{}</a:solidFill>", color(*c, opacity)),
        Some(Paint::Linear { angle, stops }) => {
            let (s, c) = angle.to_radians().sin_cos();
            let (vx, vy) = (s * w, -c * h);
            let long = vx * vx + vy * vy;
            let reach = if long > 1e-6 { (s.abs() * w * w + c.abs() * h * h) / long } else { 1.0 };
            let at = |i: usize| 0.5 + (i as f32 / (stops.len() - 1) as f32 - 0.5) / reach;
            let mut gs = String::new();
            if at(0) > 0.0005 {
                gs.push_str(&stop(0.0, stops[0], opacity));
            }
            for (i, c) in stops.iter().enumerate() {
                gs.push_str(&stop(at(i), *c, opacity));
            }
            if at(stops.len() - 1) < 0.9995 {
                gs.push_str(&stop(1.0, stops[stops.len() - 1], opacity));
            }
            let ang = if long > 1e-6 { vy.atan2(vx).to_degrees().rem_euclid(360.0) } else { 0.0 };
            format!(r#"<a:gradFill rotWithShape="1"><a:gsLst>{gs}</a:gsLst><a:lin ang="{}" scaled="0"/></a:gradFill>"#, (ang * 60_000.0).round() as i64)
        }
        Some(Paint::Radial { stops }) => {
            // PowerPoint's circle ends at the corners of the box and Tela's at the edge of the ellipse inside it, a
            // factor of the square root of two nearer; what lies beyond keeps the last colour.
            let mut gs: String = stops.iter().enumerate().map(|(i, c)| stop(i as f32 / (stops.len() - 1) as f32 * std::f32::consts::FRAC_1_SQRT_2, *c, opacity)).collect();
            gs.push_str(&stop(1.0, stops[stops.len() - 1], opacity));
            format!(r#"<a:gradFill rotWithShape="1"><a:gsLst>{gs}</a:gsLst><a:path path="circle"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path></a:gradFill>"#)
        }
    }
}

/// An outline centred on the path with round ends and joins, as the PDF and the preview draw it; a dash is a length and
/// a gap in thousandths of a percent of the width.
fn line(stroke: Option<&Stroke>, bbox: Box4, opacity: f32) -> String {
    let Some(s) = stroke else { return String::from("<a:ln><a:noFill/></a:ln>") };
    let dash = s.dash.filter(|_| s.width > 0.0).map(|(a, b)| format!(r#"<a:custDash><a:ds d="{}" sp="{}"/></a:custDash>"#, (a / s.width * 100_000.0).round() as i64, (b / s.width * 100_000.0).round() as i64)).unwrap_or_default();
    format!(r#"<a:ln w="{}" cap="rnd">{}{dash}<a:round/></a:ln>"#, emu(s.width), fill(Some(&s.paint), (bbox.2, bbox.3), opacity))
}

/// How far a corner is rounded, as the PDF draws it: circular, at most half the shorter side.
fn corner(radius: f32, w: f32, h: f32) -> f32 {
    radius.max(0.0).min(w / 2.0).min(h / 2.0)
}

/// Bézier handle length for a quarter circle.
const K: f32 = 0.552_284_8;

/// The geometry of a box with rounded corners: a preset when its corners are alike, in pairs or across, else an outline.
fn rounded(w: f32, h: f32, radii: Corners) -> String {
    let [tl, tr, br, bl] = radii.map(|r| corner(r, w, h));
    let side = w.min(h);
    let adj = |r: f32| (r / side * 100_000.0).round() as i64;
    let preset = |name: &str, guides: &[(&str, f32)]| {
        let list: String = guides.iter().map(|(g, r)| format!(r#"<a:gd name="{g}" fmla="val {}"/>"#, adj(*r))).collect();
        format!(r#"<a:prstGeom prst="{name}"><a:avLst>{list}</a:avLst></a:prstGeom>"#)
    };
    if tl == 0.0 && tr == 0.0 && br == 0.0 && bl == 0.0 {
        return preset("rect", &[]);
    }
    if tl == tr && tr == br && br == bl {
        return preset("roundRect", &[("adj", tl)]);
    }
    if tl == tr && bl == br {
        return preset("round2SameRect", &[("adj1", tl), ("adj2", bl)]);
    }
    if tl == br && tr == bl {
        return preset("round2DiagRect", &[("adj1", tl), ("adj2", tr)]);
    }
    let (ew, eh) = (emu(w), emu(h));
    let e = |v: f32| emu(v);
    let mut path = format!(r#"<a:moveTo><a:pt x="{}" y="0"/></a:moveTo><a:lnTo><a:pt x="{}" y="0"/></a:lnTo>"#, e(tl), ew - e(tr));
    let pt = |x: i64, y: i64| format!(r#"<a:pt x="{x}" y="{y}"/>"#);
    let _ = write!(path, "<a:cubicBezTo>{}{}{}</a:cubicBezTo>", pt(ew - e(tr) + e(tr * K), 0), pt(ew, e(tr - tr * K)), pt(ew, e(tr)));
    let _ = write!(path, "<a:lnTo>{}</a:lnTo>", pt(ew, eh - e(br)));
    let _ = write!(path, "<a:cubicBezTo>{}{}{}</a:cubicBezTo>", pt(ew, eh - e(br) + e(br * K)), pt(ew - e(br) + e(br * K), eh), pt(ew - e(br), eh));
    let _ = write!(path, "<a:lnTo>{}</a:lnTo>", pt(e(bl), eh));
    let _ = write!(path, "<a:cubicBezTo>{}{}{}</a:cubicBezTo>", pt(e(bl) - e(bl * K), eh), pt(0, eh - e(bl) + e(bl * K)), pt(0, eh - e(bl)));
    let _ = write!(path, "<a:lnTo>{}</a:lnTo>", pt(0, e(tl)));
    let _ = write!(path, "<a:cubicBezTo>{}{}{}</a:cubicBezTo><a:close/>", pt(0, e(tl) - e(tl * K)), pt(e(tl) - e(tl * K), 0), pt(e(tl), 0));
    custom(&path, ew, eh)
}

fn custom(path: &str, w: i64, h: i64) -> String {
    format!(r#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="{w}" h="{h}">{path}</a:path></a:pathLst></a:custGeom>"#)
}

/// A shadow PowerPoint draws itself, in place of the layers the preview stacks. Its blur radius is three standard
/// deviations of the blur where Tela's blur is two, as measured in PowerPoint.
fn shadow(s: &ShadowInfo) -> String {
    let (dist, dir) = (emu(s.dy.abs()), if s.dy < 0.0 { 16_200_000 } else { 5_400_000 });
    format!(r#"<a:effectLst><a:outerShdw blurRad="{}" dist="{dist}" dir="{dir}" algn="ctr" rotWithShape="0">{}</a:outerShdw></a:effectLst>"#, emu(s.blur * 1.5), color(s.color, s.opacity))
}

impl Slide<'_, '_> {
    fn id(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }

    fn node(&mut self, n: &Node, root: bool) -> Result<(), String> {
        let (x, y, w, h) = n.bounds;
        if let Some(angle) = n.rotate {
            self.turned += 1;
            let (id, name) = (self.id(), esc(&Self::name(n)));
            let (off, ext) = (format!(r#"<a:off x="{}" y="{}"/>"#, emu(x), emu(y)), format!(r#"<a:ext cx="{}" cy="{}"/>"#, emu(w).max(1), emu(h).max(1)));
            let _ = write!(
                self.out,
                r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm rot="{}">{off}{ext}<a:chOff x="{}" y="{}"/><a:chExt cx="{}" cy="{}"/></a:xfrm></p:grpSpPr>"#,
                (angle.rem_euclid(360.0) * 60_000.0).round() as i64,
                emu(x),
                emu(y),
                emu(w).max(1),
                emu(h).max(1)
            );
        }
        let layers = n.shadow.as_ref().map_or(0, |s| s.layers);
        if real::list_fits(n) {
            self.real_list(n);
        } else if self.turned == 0 && real::table_fits(n) {
            self.real_table(n);
        } else if let Some(block) = &n.text {
            self.text_node(n, block, layers);
        } else {
            let covers = if root { n.items.iter().skip(layers).position(|i| self.covers_page(i)).map(|i| i + layers) } else { None };
            // The shadow goes on the node's own shape: the first with a fill, or any of a shape a glow follows.
            let follows = matches!(n.kind, "ellipse" | "line" | "poly" | "arc");
            let carrier = n.items.iter().enumerate().skip(layers).find(|(_, i)| carries(i, follows)).map(|(i, _)| i);
            for (i, item) in n.items.iter().enumerate().skip(layers) {
                if Some(i) == covers {
                    if let Item::Rect { fill: f, opacity, .. } = item {
                        self.background = Some(fill(f.as_ref(), self.page, *opacity));
                    }
                    continue;
                }
                let effect = n.shadow.as_ref().filter(|_| Some(i) == carrier).map(shadow).unwrap_or_default();
                self.item(n, item, &effect)?;
            }
        }
        let real = real::list_fits(n) || (self.turned == 0 && real::table_fits(n));
        let plan = n.clip.filter(|_| !real).map(|_| clip::plan(n));
        if plan.as_ref().is_some_and(|p| p.picture) {
            self.lossy(n, "this clip holds shapes that stand out of it and PowerPoint cannot cut them: what it holds is written as one picture")?;
            self.picture_of(n)?;
        } else if !real {
            if plan.as_ref().is_some_and(|p| p.text) {
                self.lossy(n, "this clip holds text that stands out of it and PowerPoint cannot cut text: the text is written whole")?;
            }
            let cut = plan.as_ref().is_some_and(|p| p.cut);
            if let (true, Some(radius)) = (cut, n.clip) {
                self.clips.push((n.bounds, radius));
            }
            for c in &n.children {
                self.node(c, false)?;
            }
            if cut {
                self.clips.pop();
            }
        }
        if n.rotate.is_some() {
            self.out.push_str("</p:grpSp>");
            self.turned -= 1;
        }
        Ok(())
    }

    /// A plain rectangle the size of the slide, with a fill and no outline: the slide's own fill.
    fn covers_page(&self, item: &Item) -> bool {
        let Item::Rect { x, y, w, h, radius, fill, stroke: None, opacity } = item else { return false };
        fill.is_some() && *opacity >= 1.0 && radius.iter().all(|r| *r == 0.0) && self.background.is_none() && x.abs() < 0.5 && y.abs() < 0.5 && (w - self.page.0).abs() < 0.5 && (h - self.page.1).abs() < 0.5
    }

    /// `tela:` and the element's kind and line, so the selection pane reads like the deck.
    fn name(n: &Node) -> String {
        match n.origin.first().filter(|o| o.file.is_empty()) {
            Some(o) => format!("tela:{} {}", n.kind, o.line),
            None => format!("tela:{}", n.kind),
        }
    }

    /// What PowerPoint cannot show as the page has it: said, or refused when the export is strict.
    fn lossy(&mut self, n: &Node, message: &str) -> Result<(), String> {
        let line = n.origin.first().filter(|o| o.file.is_empty()).map_or(0, |o| o.line);
        if self.opts.strict {
            return Err(format!("{line}: {message}"));
        }
        self.warnings.push(Diagnostic::warning(line, message));
        Ok(())
    }

    fn warn(&mut self, n: &Node, message: String) {
        let line = n.origin.first().filter(|o| o.file.is_empty()).map_or(0, |o| o.line);
        self.warnings.push(Diagnostic::warning(line, message));
    }

    fn item(&mut self, n: &Node, item: &Item, effect: &str) -> Result<(), String> {
        match item {
            Item::Rect { x, y, w, h, radius, fill: f, stroke, opacity } => {
                let cuttable = stroke.is_none() && matches!(f, Some(Paint::Solid(_)));
                let whole = ((*x, *y, *w, *h), *radius);
                let Some(((x, y, w, h), radius)) = (if cuttable { self.within_clips(whole.0, whole.1) } else { Some(whole) }) else { return Ok(()) };
                self.shape(n, Look { geometry: rounded(w, h, radius), bounds: (x, y, w, h), paint: f.as_ref(), stroke: stroke.as_ref(), opacity: *opacity, effect, body: None })
            }
            Item::Ellipse { x, y, w, h, fill: f, stroke, opacity } => {
                self.shape(n, Look { geometry: String::from(r#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#), bounds: (*x, *y, *w, *h), paint: f.as_ref(), stroke: stroke.as_ref(), opacity: *opacity, effect, body: None })
            }
            Item::Path { cmds, fill: None, stroke: Some(stroke), opacity, .. } if let [Cmd::Move(x1, y1), Cmd::Line(x2, y2)] = cmds.as_slice() => self.connector(n, (*x1, *y1, *x2, *y2), stroke, *opacity, effect),
            Item::Path { cmds, fill: f, stroke, opacity, bbox } => {
                let (bx, by, bw, bh) = *bbox;
                let (ew, eh) = (emu(bw).max(1), emu(bh).max(1));
                let at = |x: f32, y: f32| format!(r#"<a:pt x="{}" y="{}"/>"#, emu(x - bx), emu(y - by));
                let mut path = String::new();
                for c in cmds {
                    let _ = match *c {
                        Cmd::Move(x, y) => write!(path, "<a:moveTo>{}</a:moveTo>", at(x, y)),
                        Cmd::Line(x, y) => write!(path, "<a:lnTo>{}</a:lnTo>", at(x, y)),
                        Cmd::Cubic(a, b, c, d, x, y) => write!(path, "<a:cubicBezTo>{}{}{}</a:cubicBezTo>", at(a, b), at(c, d), at(x, y)),
                        Cmd::Close => write!(path, "<a:close/>"),
                    };
                }
                self.shape(n, Look { geometry: custom(&path, ew, eh), bounds: (bx, by, bw, bh), paint: f.as_ref(), stroke: stroke.as_ref(), opacity: *opacity, effect, body: None });
            }
            Item::Text(run) => self.marker(n, run),
            Item::Image { bbox, draw, radius, opacity, path, data } => return self.picture(n, Photo { bbox: *bbox, draw: *draw, radius: *radius, opacity: *opacity, path, data }, effect),
        }
        Ok(())
    }

    /// A picture: the part of it inside its box, with the corners of the box. A picture that is cut to a box (`cover`)
    /// is cropped; one that is not (`contain`) is as large as it is drawn, in the middle of its box.
    fn picture(&mut self, n: &Node, pic: Photo, effect: &str) -> Result<(), String> {
        let name = self.media.add(pic.data).map_err(|e| format!("\"{}\": {e}", pic.path))?;
        let target = format!("../media/{name}");
        let id = match self.rels.iter().find(|r| r.target == target) {
            Some(r) => r.id.clone(),
            None => {
                let id = format!("rId{}", self.rels.len() + 2);
                self.rels.push(rel(&id, "image", target));
                id
            }
        };
        let ((bx, by, bw, bh), (dx, dy, dw, dh)) = (pic.bbox, pic.draw);
        let (x0, y0, x1, y1) = (bx.max(dx), by.max(dy), (bx + bw).min(dx + dw), (by + bh).min(dy + dh));
        if x1 <= x0 || y1 <= y0 || dw <= 0.0 || dh <= 0.0 {
            return Ok(());
        }
        // A corner of the box rounds the picture only where the picture reaches it.
        let at = |a: f32, b: f32| (a - b).abs() < 0.5;
        let [tl, tr, br, bl] = pic.radius;
        let radius = [
            if at(x0, bx) && at(y0, by) { tl } else { 0.0 },
            if at(x1, bx + bw) && at(y0, by) { tr } else { 0.0 },
            if at(x1, bx + bw) && at(y1, by + bh) { br } else { 0.0 },
            if at(x0, bx) && at(y1, by + bh) { bl } else { 0.0 },
        ];
        let Some(((x0, y0, kept_w, kept_h), radius)) = self.within_clips((x0, y0, x1 - x0, y1 - y0), radius) else { return Ok(()) };
        let (x1, y1) = (x0 + kept_w, y0 + kept_h);
        let side = |name: &str, share: f32| if share.abs() < 0.000_005 { String::new() } else { format!(r#" {name}="{}""#, (share * 100_000.0).round() as i64) };
        let crop = format!("{}{}{}{}", side("l", (x0 - dx) / dw), side("t", (y0 - dy) / dh), side("r", (dx + dw - x1) / dw), side("b", (dy + dh - y1) / dh));
        let alpha = if pic.opacity < 0.999 { format!(r#"<a:alphaModFix amt="{}"/>"#, (pic.opacity * 100_000.0).round() as i64) } else { String::new() };
        let (id_shape, shape_name) = (self.id(), esc(&Self::name(n)));
        let _ = write!(
            self.out,
            r#"<p:pic><p:nvPicPr><p:cNvPr id="{id_shape}" name="{shape_name}" descr="{}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{id}">{alpha}</a:blip><a:srcRect{crop}/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm>{}{effect}</p:spPr></p:pic>"#,
            esc(pic.path),
            emu(x0),
            emu(y0),
            emu(x1 - x0).max(1),
            emu(y1 - y0).max(1),
            rounded(x1 - x0, y1 - y0, radius)
        );
        Ok(())
    }

    /// A text element: one shape holding its words, with its fill and outline when it has any.
    fn text_node(&mut self, n: &Node, block: &TextBlock, layers: usize) {
        let background = background(n, layers);
        let mut said = Vec::new();
        let (bounds, body) = text::frame(n.bounds, block, self.opts, self.faces, &mut said);
        said.into_iter().for_each(|m| self.warn(n, m));
        let (geometry, paint, stroke, opacity) = match background {
            Some(Item::Rect { w, h, radius, fill, stroke, opacity, .. }) => (rounded(*w, *h, *radius), fill.as_ref(), stroke.as_ref(), *opacity),
            _ => (rounded(0.0, 0.0, [0.0; 4]), None, None, 1.0),
        };
        let effect = match (&n.shadow, paint) {
            (Some(sh), Some(_)) => shadow(sh),
            (Some(_), None) => {
                self.warn(n, String::from("a shadow on a text with no fill is not written: PowerPoint would shadow the letters"));
                String::new()
            }
            _ => String::new(),
        };
        self.shape(n, Look { geometry, bounds, paint, stroke, opacity, effect: &effect, body: Some((&body, background.is_none())) });
    }

    /// A list's marker: the glyphs the layout drew, as a one-line text at the same baseline.
    fn marker(&mut self, n: &Node, run: &TextRun) {
        let height = run.size * 1.25;
        let width = run.glyphs.last().map_or(0.0, |g| g.x + g.advance - run.x).max(1.0);
        let piece = Piece { text: run.text.trim_end().to_string(), face: run.face, size: run.size, color: run.color, opacity: run.opacity, underline: None, strike: None, tracking: 0.0, slide_number: false };
        let block = TextBlock {
            inner: (run.x, run.baseline - height, width, height),
            padding: [0.0; 4],
            align: TextAlign::Left,
            paragraphs: vec![vec![TextLine { baseline: run.baseline, height, pieces: vec![piece] }]],
        };
        let mut said = Vec::new();
        let (bounds, body) = text::frame(block.inner, &block, &Options { reflow: false, ..Options::default() }, self.faces, &mut said);
        said.into_iter().for_each(|m| self.warn(n, m));
        self.shape(n, Look { geometry: rounded(0.0, 0.0, [0.0; 4]), bounds, paint: None, stroke: None, opacity: 1.0, effect: "", body: Some((&body, true)) });
    }

    fn shape(&mut self, n: &Node, look: Look) {
        let id = self.id();
        let name = esc(&Self::name(n));
        let Look { geometry, bounds: (x, y, w, h), paint, stroke, opacity, effect, body } = look;
        let paint = fill(paint, (w, h), opacity);
        let (text_box, body) = match body {
            Some((b, only_text)) => (if only_text { r#" txBox="1""# } else { "" }, b),
            None => ("", ""),
        };
        let _ = write!(
            self.out,
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr{text_box}/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm>{geometry}{paint}{}{effect}</p:spPr>{body}</p:sp>"#,
            emu(x),
            emu(y),
            emu(w).max(1),
            emu(h).max(1),
            line(stroke, (x, y, w, h), opacity)
        );
    }

    /// A straight stroke between two points: a connector, whose box is the two points and which flips to run the other way.
    fn connector(&mut self, n: &Node, (x1, y1, x2, y2): Box4, stroke: &Stroke, opacity: f32, effect: &str) {
        let id = self.id();
        let name = esc(&Self::name(n));
        let flips = format!("{}{}", if x2 < x1 { r#" flipH="1""# } else { "" }, if y2 < y1 { r#" flipV="1""# } else { "" });
        let _ = write!(
            self.out,
            r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm{flips}><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom>{}{effect}</p:spPr></p:cxnSp>"#,
            emu(x1.min(x2)),
            emu(y1.min(y2)),
            emu((x2 - x1).abs()),
            emu((y2 - y1).abs()),
            line(Some(stroke), (x1.min(x2), y1.min(y2), (x2 - x1).abs(), (y2 - y1).abs()), opacity)
        );
    }
}

/// An image as the layout drew it.
struct Photo<'a> {
    bbox: Box4,
    draw: Box4,
    radius: Corners,
    opacity: f32,
    path: &'a str,
    data: &'a Picture,
}

/// What a shape is made of: its outline, its box, how it is painted and stroked, and the words in it, if any, with
/// whether it is only words (a text box) or a shape with words in it.
struct Look<'a> {
    geometry: String,
    bounds: Box4,
    paint: Option<&'a Paint>,
    stroke: Option<&'a Stroke>,
    opacity: f32,
    effect: &'a str,
    body: Option<(&'a str, bool)>,
}

/// The rectangle that is a text's own fill and outline: the one that covers its box.
fn background(n: &Node, layers: usize) -> Option<&Item> {
    n.items.iter().skip(layers).find(|i| matches!(i, Item::Rect { x, y, w, h, .. } if (x - n.bounds.0).abs() < 0.5 && (y - n.bounds.1).abs() < 0.5 && (w - n.bounds.2).abs() < 0.5 && (h - n.bounds.3).abs() < 0.5))
}

/// Whether a shape can carry its node's shadow: one with a fill, or any of a shape whose shadow follows its outline.
fn carries(item: &Item, follows: bool) -> bool {
    match item {
        Item::Rect { fill, .. } | Item::Ellipse { fill, .. } | Item::Path { fill, .. } => fill.is_some() || follows,
        Item::Text(_) => false,
        Item::Image { .. } => true,
    }
}
