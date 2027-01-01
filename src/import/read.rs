//! Reads a .pptx: the package, its relationships, the theme, what a placeholder inherits, and the shape tree, into the
//! pixels and resolved values of `model`.

use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read};
use std::rc::Rc;
use std::sync::OnceLock;

use roxmltree::{Document, Node};

use super::color::{self, Color};
use super::geom;
use super::model::*;

type N<'a> = Node<'a, 'a>;

const EMU: f64 = 6350.0;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// Line height of a font at 100% line spacing, as a multiple of its size.
const NATURAL_LEADING: f64 = 1.2;
/// Stands in a run's text for the slide number field.
pub const SLIDE_NUMBER: char = '\u{E000}';
/// Symbols the built-in fonts cannot draw, and the nearest they can.
const SUBSTITUTES: [(char, char); 10] = [('⚬', '◦'), ('➢', '►'), ('➤', '►'), ('➔', '►'), ('✔', '✓'), ('✘', '✗'), ('❑', '□'), ('✪', '★'), ('✦', '◆'), ('☑', '✓')];

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name)
}

fn children<'a>(n: N<'a>, name: &'a str) -> impl Iterator<Item = N<'a>> {
    n.children().filter(move |c| c.is_element() && c.tag_name().name() == name)
}

fn num(n: N, name: &str) -> Option<f64> {
    n.attribute(name).and_then(|v| v.parse().ok())
}

fn px(n: N, name: &str) -> Option<f64> {
    num(n, name).map(|v| v / EMU)
}

fn flag(n: N, name: &str) -> Option<bool> {
    n.attribute(name).map(|v| matches!(v, "1" | "true" | "on"))
}

fn rid<'a>(n: N<'a>, name: &str) -> Option<&'a str> {
    n.attribute((REL, name))
}

#[derive(Clone, Debug)]
struct Rel {
    kind: String,
    target: String,
}

type Rels = HashMap<String, Rel>;

fn resolve_path(base: &str, target: &str) -> String {
    let (mut parts, relative): (Vec<&str>, &str) = match target.strip_prefix('/') {
        Some(absolute) => (Vec::new(), absolute),
        None => (base.rsplit_once('/').map_or(Vec::new(), |(d, _)| d.split('/').collect()), target),
    };
    for s in relative.split('/') {
        match s {
            ".." => _ = parts.pop(),
            "." | "" => {}
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// A scheme's colours and fonts, and how the master maps `bg1`, `tx1` and the others to them.
struct Env<'a> {
    colors: HashMap<String, Color>,
    map: HashMap<String, String>,
    major: String,
    minor: String,
    theme: N<'a>,
}

impl Env<'_> {
    fn scheme(&self, name: &str) -> Option<Color> {
        let name = self.map.get(name).map_or(name, String::as_str);
        self.colors.get(name).copied()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Fill {
    /// Nothing written: whatever is inherited.
    #[default]
    Inherit,
    None,
    Paint(Paint),
}

impl Fill {
    fn or(self, other: Fill) -> Fill {
        if self == Fill::Inherit { other } else { self }
    }

    fn paint(self) -> Option<Paint> {
        match self {
            Fill::Paint(p) => Some(p),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
struct LineSpec {
    width: Option<f64>,
    fill: Fill,
    dash: Option<String>,
    custom: Option<(f64, f64)>,
}

impl LineSpec {
    fn inherit() -> LineSpec {
        LineSpec { width: None, fill: Fill::Inherit, dash: None, custom: None }
    }

    /// `self` is the higher priority.
    fn over(self, base: LineSpec) -> LineSpec {
        LineSpec { width: self.width.or(base.width), fill: self.fill.or(base.fill), dash: self.dash.or(base.dash), custom: self.custom.or(base.custom) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sp {
    Pct(f64),
    Pts(f64),
}

#[derive(Clone, Default, Debug)]
struct RPr {
    size: Option<f64>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    caps: Option<bool>,
    /// Letter spacing in points.
    spacing: Option<f64>,
    color: Option<Color>,
    font: Option<String>,
    baseline: Option<f64>,
}

impl RPr {
    fn over(&mut self, o: &RPr) {
        macro_rules! take {
            ($($f:ident),*) => { $(if o.$f.is_some() { self.$f = o.$f.clone(); })* };
        }
        take!(size, bold, italic, underline, strike, caps, spacing, color, font, baseline);
    }
}

#[derive(Clone, Default, Debug)]
struct PPr {
    marl: Option<f64>,
    indent: Option<f64>,
    algn: Option<Align>,
    line: Option<Sp>,
    before: Option<Sp>,
    after: Option<Sp>,
    bullet: Option<Bullet>,
    bullet_color: Option<Color>,
    r: RPr,
}

impl PPr {
    fn over(&mut self, o: &PPr) {
        macro_rules! take {
            ($($f:ident),*) => { $(if o.$f.is_some() { self.$f = o.$f.clone(); })* };
        }
        take!(marl, indent, algn, line, before, after, bullet, bullet_color);
        self.r.over(&o.r);
    }
}

type Levels = [PPr; 9];

#[derive(Clone, Debug, Default)]
struct Body {
    inset: [Option<f64>; 4],
    anchor: Option<Anchor>,
    wrap: Option<bool>,
}

#[derive(Clone, Default)]
struct Scope<'a> {
    rels: Rels,
    layout: Option<N<'a>>,
    master: Option<N<'a>>,
    styles: Option<N<'a>>,
}

#[derive(Clone, Copy)]
struct Xform {
    ox: f64,
    oy: f64,
    sx: f64,
    sy: f64,
}

#[derive(Default)]
struct TablePart {
    fill: Fill,
    bold: Option<bool>,
    color: Option<Color>,
}

#[derive(Default)]
struct TableStyle {
    parts: HashMap<String, TablePart>,
}

const MEDIUM_STYLE_2_ID: &str = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}";

/// PowerPoint's default table style, which a deck names by id without defining it.
const MEDIUM_STYLE_2: &str = r#"<tblStyle xmlns="a" styleId="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}">
<wholeTbl><tcTxStyle><schemeClr val="dk1"/></tcTxStyle><tcStyle><fill><solidFill><schemeClr val="accent1"><tint val="20000"/></schemeClr></solidFill></fill></tcStyle></wholeTbl>
<band1H><tcStyle><fill><solidFill><schemeClr val="accent1"><tint val="40000"/></schemeClr></solidFill></fill></tcStyle></band1H>
<band1V><tcStyle><fill><solidFill><schemeClr val="accent1"><tint val="40000"/></schemeClr></solidFill></fill></tcStyle></band1V>
<lastCol><tcTxStyle b="on"><schemeClr val="lt1"/></tcTxStyle><tcStyle><fill><solidFill><schemeClr val="accent1"/></solidFill></fill></tcStyle></lastCol>
<firstCol><tcTxStyle b="on"><schemeClr val="lt1"/></tcTxStyle><tcStyle><fill><solidFill><schemeClr val="accent1"/></solidFill></fill></tcStyle></firstCol>
<lastRow><tcTxStyle b="on"><schemeClr val="lt1"/></tcTxStyle><tcStyle><fill><solidFill><schemeClr val="accent1"/></solidFill></fill></tcStyle></lastRow>
<firstRow><tcTxStyle b="on"><schemeClr val="lt1"/></tcTxStyle><tcStyle><fill><solidFill><schemeClr val="accent1"/></solidFill></fill></tcStyle></firstRow>
</tblStyle>"#;

static BUILT_IN_TABLE_STYLE: OnceLock<Document<'static>> = OnceLock::new();

pub struct Package {
    texts: BTreeMap<String, String>,
    blobs: BTreeMap<String, Vec<u8>>,
}

impl Package {
    pub fn open(bytes: &[u8]) -> Result<Package, String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("not a .pptx file: {e}"))?;
        let (mut texts, mut blobs) = (BTreeMap::new(), BTreeMap::new());
        let mut unpacked = 0;
        for i in 0..zip.len() {
            let file = zip.by_index(i).map_err(|e| format!("the package is damaged: {e}"))?;
            if file.is_dir() {
                continue;
            }
            let Ok(name) = file.name().map(|n| n.into_owned()) else { continue };
            let mut data = Vec::new();
            file.take(256 << 20).read_to_end(&mut data).map_err(|e| format!("{name}: {e}"))?;
            unpacked += data.len();
            if unpacked > 1 << 30 {
                return Err(String::from("the package is larger than 1 GB unpacked"));
            }
            if name.ends_with(".xml") || name.ends_with(".rels") {
                let text = String::from_utf8_lossy(&data).trim_start_matches('\u{feff}').to_string();
                texts.insert(name, text);
            } else if name.starts_with("ppt/media/") {
                blobs.insert(name, data);
            }
        }
        if !texts.contains_key("ppt/presentation.xml") {
            return Err(String::from("not a PowerPoint presentation: ppt/presentation.xml is missing"));
        }
        Ok(Package { texts, blobs })
    }
}

pub fn read(package: &Package) -> Result<Deck, String> {
    let mut docs = BTreeMap::new();
    for (name, text) in &package.texts {
        match Document::parse(text) {
            Ok(d) => _ = docs.insert(name.as_str(), d),
            Err(e) if name == "ppt/presentation.xml" => return Err(format!("{name}: {e}")),
            Err(_) => {}
        }
    }
    let mut r = Reader {
        docs: &docs,
        blobs: &package.blobs,
        media: BTreeMap::new(),
        media_names: HashMap::new(),
        losses: Vec::new(),
        slide: 0,
        nesting: 0,
        env: None,
        envs: HashMap::new(),
        default_levels: Default::default(),
        styles: HashMap::new(),
    };
    r.deck()
}

struct Reader<'a> {
    docs: &'a BTreeMap<&'a str, Document<'a>>,
    blobs: &'a BTreeMap<String, Vec<u8>>,
    media: BTreeMap<String, Vec<u8>>,
    media_names: HashMap<String, Option<String>>,
    losses: Vec<Loss>,
    slide: usize,
    /// How many groups deep the shape being read is.
    nesting: usize,
    env: Option<Rc<Env<'a>>>,
    envs: HashMap<String, Rc<Env<'a>>>,
    default_levels: Levels,
    styles: HashMap<String, Rc<TableStyle>>,
}

impl<'a> Reader<'a> {
    fn lose(&mut self, kind: LossKind, what: &str, detail: impl Into<String>) {
        let loss = Loss { slide: self.slide, kind, what: what.to_string(), detail: detail.into() };
        if !self.losses.contains(&loss) {
            self.losses.push(loss);
        }
    }

    /// The text with each symbol the built-in fonts lack put as the nearest one they have, and each said once.
    fn drawable(&mut self, text: &str) -> String {
        text.chars()
            .map(|c| match SUBSTITUTES.iter().find(|(from, _)| *from == c) {
                Some(&(from, to)) => {
                    self.lose(LossKind::Approximated, "glyph", format!("{from} is drawn as {to}: the built-in fonts do not have it"));
                    to
                }
                None => c,
            })
            .collect()
    }

    fn doc(&self, path: &str) -> Option<&'a Document<'a>> {
        self.docs.get(path)
    }

    fn rels(&self, part: &str) -> Rels {
        let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
        let Some(doc) = self.doc(&format!("{dir}/_rels/{file}.rels")) else { return Rels::new() };
        doc.root_element()
            .children()
            .filter(|c| c.has_tag_name("Relationship") && c.attribute("TargetMode") != Some("External"))
            .filter_map(|c| {
                let target = resolve_path(part, c.attribute("Target")?);
                Some((c.attribute("Id")?.to_string(), Rel { kind: c.attribute("Type")?.rsplit('/').next()?.to_string(), target }))
            })
            .collect()
    }

    fn rel_target(rels: &Rels, kind: &str) -> Option<String> {
        rels.values().find(|r| r.kind == kind).map(|r| r.target.clone())
    }

    fn env(&self) -> &Env<'a> {
        self.env.as_ref().expect("a theme is set before shapes are read")
    }

    fn color_el(&mut self, el: N<'a>, ph: Option<Color>) -> Option<Color> {
        let env = self.env.clone()?;
        let (c, unknown) = color::resolve(el, &|n| env.scheme(n), ph)?;
        for u in unknown {
            self.lose(LossKind::Approximated, "colour transform", format!("`{u}` ignored"));
        }
        Some(c)
    }

    /// The colour written as the first element child of `parent`.
    fn color_in(&mut self, parent: N<'a>, ph: Option<Color>) -> Option<Color> {
        let el = parent.children().find(|c| c.is_element() && matches!(c.tag_name().name(), "srgbClr" | "schemeClr" | "sysClr" | "prstClr" | "hslClr" | "scrgbClr"))?;
        self.color_el(el, ph)
    }

    fn media_for(&mut self, path: &str) -> Option<String> {
        if let Some(known) = self.media_names.get(path) {
            return known.clone();
        }
        let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        let name = path.rsplit('/').next().unwrap_or(path);
        let out = if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            self.lose(LossKind::Dropped, "picture format", format!("{name} is not PNG, JPEG or WebP"));
            None
        } else if let Some(data) = self.blobs.get(path) {
            let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect();
            let mut unique = format!("media/{safe}");
            let mut n = 1;
            while self.media.contains_key(&unique) {
                n += 1;
                unique = format!("media/{n}-{safe}");
            }
            self.media.insert(unique.clone(), data.clone());
            Some(unique)
        } else {
            self.lose(LossKind::Dropped, "picture", format!("{path} is missing from the package"));
            None
        };
        self.media_names.insert(path.to_string(), out.clone());
        out
    }

    // ---- the deck ----

    fn deck(&mut self) -> Result<Deck, String> {
        let pres = self.doc("ppt/presentation.xml").ok_or("ppt/presentation.xml cannot be read")?;
        let root = pres.root_element();
        let size = child(root, "sldSz").ok_or("presentation.xml has no slide size")?;
        let (width, height) = (px(size, "cx").unwrap_or(1920.0), px(size, "cy").unwrap_or(1080.0));
        let rels = self.rels("ppt/presentation.xml");
        let slide_paths: Vec<String> = child(root, "sldIdLst")
            .into_iter()
            .flat_map(|l| children(l, "sldId"))
            .filter_map(|s| rels.get(rid(s, "id")?).map(|r| r.target.clone()))
            .collect();
        if slide_paths.is_empty() {
            return Err(String::from("the presentation has no slides"));
        }
        let default_style = child(root, "defaultTextStyle");

        let mut deck = Deck { width, height, scheme: Vec::new(), font: String::new(), size: 36.0, color: Color::BLACK, fill: None, masters: Vec::new(), layouts: Vec::new(), slides: Vec::new(), media: Vec::new(), losses: Vec::new() };
        let mut masters: HashMap<String, usize> = HashMap::new();
        let mut layouts: HashMap<String, usize> = HashMap::new();

        for (i, path) in slide_paths.iter().enumerate() {
            self.slide = i + 1;
            let Some(slide_doc) = self.doc(path) else {
                self.lose(LossKind::Dropped, "slide", format!("{path} cannot be read"));
                deck.slides.push(Slide { layout: None, master_shapes: false, fill: None, shapes: Vec::new(), notes: Vec::new() });
                continue;
            };
            let srels = self.rels(path);
            let layout_path = Self::rel_target(&srels, "slideLayout");
            let layout_doc = layout_path.as_deref().and_then(|p| self.doc(p));
            let lrels = layout_path.as_deref().map(|p| self.rels(p)).unwrap_or_default();
            let master_path = Self::rel_target(&lrels, "slideMaster");
            let master_doc = master_path.as_deref().and_then(|p| self.doc(p));
            let mrels = master_path.as_deref().map(|p| self.rels(p)).unwrap_or_default();
            let Some(master_doc) = master_doc else {
                self.lose(LossKind::Dropped, "slide", format!("{path} has no master"));
                continue;
            };
            let master_path = master_path.unwrap();
            self.set_env(&master_path, &mrels, master_doc);
            let master_env = self.env.clone().expect("set_env sets it");
            self.use_env(master_env.clone(), default_style);
            if deck.scheme.is_empty() {
                let env = self.env();
                deck.scheme = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"].iter().filter_map(|n| env.colors.get(*n).map(|c| (n.to_string(), *c))).collect();
                let minor = env.minor.clone();
                let tx1 = env.scheme("tx1").unwrap_or(Color::BLACK);
                let l0 = &self.default_levels[0].r;
                deck.font = self.font_name(l0.font.as_deref().unwrap_or("+mn-lt"), &minor);
                deck.size = l0.size.unwrap_or(36.0);
                deck.color = l0.color.unwrap_or(tx1);
                let master_root = master_doc.root_element();
                deck.fill = child(master_root, "cSld").and_then(|c| self.background(c, &mrels));
            }

            let at_origin = Xform { ox: 0.0, oy: 0.0, sx: 1.0, sy: 1.0 };
            let mi = *masters.entry(master_path.clone()).or_insert_with(|| deck.masters.len());
            if mi == deck.masters.len() {
                self.slide = 0;
                let tree = child(child(master_doc.root_element(), "cSld").unwrap_or(master_doc.root_element()), "spTree");
                let sc = Scope { rels: mrels.clone(), ..Default::default() };
                let shapes = tree.map(|t| self.shapes(t, &sc, at_origin, true)).unwrap_or_default();
                deck.masters.push(shapes);
                self.slide = i + 1;
            }

            // A layout, then a slide, may map the theme's colours to the roles differently from the master.
            let layout_env = layout_doc.map_or(master_env.clone(), |d| self.with_color_map(&master_env, d.root_element()));
            self.use_env(layout_env.clone(), default_style);
            let layout_fill = layout_doc.and_then(|d| child(d.root_element(), "cSld")).and_then(|c| self.background(c, &lrels));
            let mut li = layout_path.as_ref().and_then(|lp| layouts.get(lp).copied());
            if let (None, Some(doc), Some(lp)) = (li, layout_doc, &layout_path) {
                let root = doc.root_element();
                if let Some(tree) = child(root, "cSld").and_then(|c| child(c, "spTree")) {
                    self.slide = 0;
                    let sc = Scope { rels: lrels.clone(), ..Default::default() };
                    let shapes = self.shapes(tree, &sc, at_origin, true);
                    self.slide = i + 1;
                    let name = child(root, "cSld").and_then(|c| c.attribute("name")).unwrap_or("layout").to_string();
                    deck.layouts.push(Layout { name, master: mi, shows_master: root.attribute("showMasterSp") != Some("0"), shapes });
                    layouts.insert(lp.clone(), deck.layouts.len() - 1);
                    li = Some(deck.layouts.len() - 1);
                }
            }

            let sroot = slide_doc.root_element();
            let slide_env = self.with_color_map(&layout_env, sroot);
            self.use_env(slide_env, default_style);
            let cs = child(sroot, "cSld");
            let own_fill = cs.and_then(|c| self.background(c, &srels));
            let fill = own_fill.or(layout_fill);
            let sc = Scope {
                rels: srels.clone(),
                layout: layout_doc.and_then(|d| child(child(d.root_element(), "cSld")?, "spTree")),
                master: child(child(master_doc.root_element(), "cSld").unwrap_or(master_doc.root_element()), "spTree"),
                styles: child(master_doc.root_element(), "txStyles"),
            };
            let shapes = cs.and_then(|c| child(c, "spTree")).map(|t| self.shapes(t, &sc, at_origin, false)).unwrap_or_default();
            let notes = Self::rel_target(&srels, "notesSlide").map(|p| self.notes(&p)).unwrap_or_default();
            if let Some(n) = child(sroot, "transition") {
                let kind = n.children().find(Node::is_element).map_or("transition", |k| k.tag_name().name());
                self.lose(LossKind::Dropped, "transition", format!("`{kind}` between slides"));
            }
            if child(sroot, "timing").is_some() {
                self.lose(LossKind::Dropped, "animation", "the slide's animations");
            }
            deck.slides.push(Slide { layout: li, master_shapes: sroot.attribute("showMasterSp") != Some("0"), fill, shapes, notes });
        }
        deck.media = std::mem::take(&mut self.media).into_iter().collect();
        deck.losses = std::mem::take(&mut self.losses);
        Ok(deck)
    }

    /// The environment with the colour mapping `part` overrides, or the same one when it overrides nothing.
    fn with_color_map(&self, base: &Rc<Env<'a>>, part: N<'a>) -> Rc<Env<'a>> {
        let Some(over) = child(part, "clrMapOvr").and_then(|o| child(o, "overrideClrMapping")) else { return base.clone() };
        Rc::new(Env { colors: base.colors.clone(), map: over.attributes().map(|a| (a.name().to_string(), a.value().to_string())).collect(), major: base.major.clone(), minor: base.minor.clone(), theme: base.theme })
    }

    fn use_env(&mut self, env: Rc<Env<'a>>, default_style: Option<N<'a>>) {
        self.env = Some(env);
        self.default_levels = self.base_levels(default_style);
    }

    fn set_env(&mut self, master_path: &str, mrels: &Rels, master: &'a Document<'a>) {
        if let Some(e) = self.envs.get(master_path) {
            self.env = Some(e.clone());
            return;
        }
        let theme_doc = Self::rel_target(mrels, "theme").and_then(|p| self.doc(&p));
        let theme = theme_doc.map(|d| d.root_element()).unwrap_or_else(|| master.root_element());
        let mut colors = HashMap::new();
        if let Some(scheme) = descendant(theme, "clrScheme") {
            for c in scheme.children().filter(Node::is_element) {
                let name = c.tag_name().name().to_string();
                if let Some(el) = c.children().find(Node::is_element) {
                    let hex = el.attribute("lastClr").or(el.attribute("val"));
                    if let Some(col) = hex.and_then(Color::parse) {
                        colors.insert(name, col);
                    } else if el.tag_name().name() == "sysClr" {
                        colors.insert(name.clone(), if el.attribute("val") == Some("windowText") { Color::BLACK } else { Color::WHITE });
                    }
                }
            }
        }
        let map = child(master.root_element(), "clrMap").map(|m| m.attributes().map(|a| (a.name().to_string(), a.value().to_string())).collect()).unwrap_or_default();
        let font = |which: &str| descendant(theme, which).and_then(|f| child(f, "latin")).and_then(|l| l.attribute("typeface")).unwrap_or("Calibri").to_string();
        let env = Rc::new(Env { colors, map, major: font("majorFont"), minor: font("minorFont"), theme });
        self.envs.insert(master_path.to_string(), env.clone());
        self.env = Some(env);
    }

    fn font_name(&self, face: &str, minor: &str) -> String {
        let env = self.env();
        match face {
            "+mn-lt" | "+mn-ea" | "+mn-cs" => minor.to_string(),
            "+mj-lt" | "+mj-ea" | "+mj-cs" => env.major.clone(),
            other => other.to_string(),
        }
    }

    // ---- backgrounds, fills, lines, effects ----

    /// The slide, layout or master background written in a `p:cSld`.
    fn background(&mut self, csld: N<'a>, rels: &Rels) -> Option<Paint> {
        let bg = child(csld, "bg")?;
        if let Some(props) = child(bg, "bgPr") {
            return self.fill_in(props, rels, None).paint();
        }
        let reference = child(bg, "bgRef")?;
        let idx: usize = reference.attribute("idx")?.parse().ok()?;
        let ph = self.color_in(reference, None);
        self.theme_fill(idx, ph, rels).paint()
    }

    /// An entry of the theme's fill styles: 1 to 3 the fills, 1001 on the background fills.
    fn theme_fill(&mut self, idx: usize, ph: Option<Color>, rels: &Rels) -> Fill {
        if idx == 0 {
            return Fill::None;
        }
        let (list, at) = if idx >= 1001 { ("bgFillStyleLst", idx - 1001) } else { ("fillStyleLst", idx - 1) };
        let theme = self.env().theme;
        let Some(entry) = descendant(theme, list).and_then(|l| l.children().filter(Node::is_element).nth(at)) else { return Fill::Inherit };
        self.fill_el(entry, rels, ph)
    }

    /// The fill written as a child of `parent`.
    fn fill_in(&mut self, parent: N<'a>, rels: &Rels, ph: Option<Color>) -> Fill {
        for c in parent.children().filter(Node::is_element) {
            if matches!(c.tag_name().name(), "noFill" | "solidFill" | "gradFill" | "blipFill" | "pattFill" | "grpFill") {
                return self.fill_el(c, rels, ph);
            }
        }
        Fill::Inherit
    }

    fn fill_el(&mut self, el: N<'a>, rels: &Rels, ph: Option<Color>) -> Fill {
        match el.tag_name().name() {
            "noFill" => Fill::None,
            "solidFill" => self.color_in(el, ph).map_or(Fill::Inherit, |c| Fill::Paint(Paint::Solid(c))),
            "gradFill" => {
                let mut stops: Vec<(f64, Color)> = child(el, "gsLst")
                    .into_iter()
                    .flat_map(|l| children(l, "gs"))
                    .filter_map(|gs| Some((num(gs, "pos")? / 100_000.0, self.color_in(gs, ph)?)))
                    .collect();
                if stops.is_empty() {
                    return Fill::Inherit;
                }
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                if stops.len() == 1 {
                    return Fill::Paint(Paint::Solid(stops[0].1));
                }
                let n = stops.len();
                let at = |t: f64| {
                    let hi = stops.iter().position(|(p, _)| *p >= t).unwrap_or(n - 1);
                    let lo = hi.saturating_sub(1);
                    let (a, b) = (stops[lo], stops[hi]);
                    if (b.0 - a.0).abs() < 1e-9 { a.1 } else { a.1.mix(b.1, ((t - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)) }
                };
                if let Some(path) = child(el, "path") {
                    if path.attribute("path") != Some("circle") {
                        self.lose(LossKind::Approximated, "gradient", "a rectangular gradient was drawn as a circular one");
                    }
                    // PowerPoint's last stop is at the corners; Tela's is at the middle of the sides.
                    let colors = (0..6).map(|i| (i as f64 / 5.0, at(i as f64 / 5.0 / std::f64::consts::SQRT_2))).collect();
                    return Fill::Paint(Paint::Radial { stops: colors });
                }
                let even = stops.iter().enumerate().all(|(i, (p, _))| (p - i as f64 / (n - 1) as f64).abs() < 0.02);
                let colors: Vec<(f64, Color)> = if even {
                    stops.clone()
                } else {
                    self.lose(LossKind::Approximated, "gradient stops", "uneven stops were resampled to even ones");
                    (0..6).map(|i| (i as f64 / 5.0, at(i as f64 / 5.0))).collect()
                };
                let ang = child(el, "lin").and_then(|l| num(l, "ang")).unwrap_or(0.0) / 60_000.0;
                Fill::Paint(Paint::Linear { angle: (ang + 90.0).rem_euclid(360.0), stops: colors })
            }
            "blipFill" => {
                let Some(blip) = child(el, "blip") else { return Fill::Inherit };
                let alpha = child(blip, "alphaModFix").and_then(|a| num(a, "amt")).map_or(1.0, |v| v / 100_000.0);
                let target = rid(blip, "embed").and_then(|id| rels.get(id)).map(|r| r.target.clone());
                if child(el, "tile").is_some() {
                    self.lose(LossKind::Approximated, "tiled picture", "a picture that repeats was drawn once, stretched");
                }
                // The stretch rectangle is inset from the shape's box, outward where negative; the source rectangle is
                // the part of the picture that goes into it.
                let edges = |n: Option<N<'a>>| ["l", "t", "r", "b"].map(|k| n.and_then(|n| num(n, k)).unwrap_or(0.0) / 100_000.0);
                let [fl, ft, fr, fb] = edges(child(el, "stretch").and_then(|s| child(s, "fillRect")));
                let [sl, st, sr, sb] = edges(child(el, "srcRect"));
                let (kept_w, kept_h) = (1.0 - sl - sr, 1.0 - st - sb);
                let (rect_w, rect_h) = (1.0 - fl - fr, 1.0 - ft - fb);
                let rect = if kept_w > 0.01 && kept_h > 0.01 && rect_w > 0.01 && rect_h > 0.01 {
                    let (w, h) = (rect_w / kept_w, rect_h / kept_h);
                    [fl - sl * w, ft - st * h, w, h]
                } else {
                    [0.0, 0.0, 1.0, 1.0]
                };
                match target.and_then(|t| self.media_for(&t)) {
                    Some(media) => Fill::Paint(Paint::Image { media, alpha, rect }),
                    None => Fill::Inherit,
                }
            }
            "pattFill" => {
                self.lose(LossKind::Approximated, "pattern fill", "drawn as its foreground colour");
                child(el, "fgClr").and_then(|f| self.color_in(f, ph)).map_or(Fill::Inherit, |c| Fill::Paint(Paint::Solid(c)))
            }
            _ => Fill::Inherit,
        }
    }

    fn line_el(&mut self, ln: N<'a>, rels: &Rels, ph: Option<Color>) -> LineSpec {
        let mut spec = LineSpec::inherit();
        spec.width = px(ln, "w");
        spec.fill = self.fill_in(ln, rels, ph);
        if let Some(d) = child(ln, "prstDash") {
            spec.dash = d.attribute("val").map(str::to_string);
        }
        if let Some(c) = child(ln, "custDash") {
            let ds: Vec<_> = children(c, "ds").collect();
            if let Some(first) = ds.first() {
                spec.custom = Some((num(*first, "d").unwrap_or(100_000.0) / 100_000.0, num(*first, "sp").unwrap_or(100_000.0) / 100_000.0));
            }
            if ds.len() > 1 {
                self.lose(LossKind::Approximated, "dash pattern", "a dash pattern with several parts was drawn with its first");
            }
        }
        if child(ln, "headEnd").is_some_and(|e| e.attribute("type").is_some_and(|t| t != "none")) || child(ln, "tailEnd").is_some_and(|e| e.attribute("type").is_some_and(|t| t != "none")) {
            self.lose(LossKind::Dropped, "arrowhead", "line ends have no arrowheads");
        }
        spec
    }

    /// An entry of the theme's line styles (1 to 3).
    fn theme_line(&mut self, idx: usize, ph: Option<Color>, rels: &Rels) -> LineSpec {
        if idx == 0 {
            return LineSpec { fill: Fill::None, ..LineSpec::inherit() };
        }
        let theme = self.env().theme;
        match descendant(theme, "lnStyleLst").and_then(|l| l.children().filter(Node::is_element).nth(idx - 1)) {
            Some(ln) => self.line_el(ln, rels, ph),
            None => LineSpec::inherit(),
        }
    }

    fn stroke(&mut self, spec: LineSpec) -> Option<Stroke> {
        let paint = match spec.fill {
            Fill::Paint(p) => p,
            _ => return None,
        };
        let width = spec.width.unwrap_or(1.5);
        if width <= 0.0 {
            return None;
        }
        let dash = match (spec.custom, spec.dash.as_deref()) {
            (Some((d, s)), _) => Some((d * width, s * width)),
            (None, Some("dot" | "sysDot")) => Some((width, width)),
            (None, Some("dash")) => Some((4.0 * width, 3.0 * width)),
            (None, Some("sysDash")) => Some((3.0 * width, width)),
            (None, Some("lgDash")) => Some((8.0 * width, 3.0 * width)),
            (None, Some(p @ ("dashDot" | "sysDashDot" | "lgDashDot" | "lgDashDotDot" | "sysDashDotDot"))) => {
                self.lose(LossKind::Approximated, "dash pattern", format!("`{p}` was drawn as plain dashes"));
                Some((4.0 * width, 3.0 * width))
            }
            _ => None,
        };
        // Tela's dashes have round ends, so each is as long as the length plus the width.
        let dash = dash.map(|(d, g)| ((d - width).max(0.0), g + width.min(d)));
        Some(Stroke { width, paint, dash })
    }

    fn effects(&mut self, list: N<'a>, ph: Option<Color>) -> Option<Shadow> {
        let mut found = None;
        for e in list.children().filter(Node::is_element) {
            match e.tag_name().name() {
                "outerShdw" => {
                    let color = self.color_in(e, ph).unwrap_or(Color::BLACK.with_alpha(0.4));
                    let dir = num(e, "dir").unwrap_or(0.0) / 60_000.0;
                    let dist = px(e, "dist").unwrap_or(0.0);
                    if dist > 0.5 && dir.to_radians().cos().abs() * dist > 1.5 {
                        self.lose(LossKind::Approximated, "shadow direction", "the sideways offset of a shadow is lost");
                    }
                    found = Some(Shadow { blur: px(e, "blurRad").unwrap_or(0.0), offset: dist * dir.to_radians().sin(), color });
                }
                "glow" => {
                    let color = self.color_in(e, ph).unwrap_or(Color::BLACK.with_alpha(0.4));
                    found = Some(Shadow { blur: px(e, "rad").unwrap_or(0.0), offset: 0.0, color });
                }
                "innerShdw" | "prstShdw" | "reflection" | "softEdge" => self.lose(LossKind::Dropped, "effect", e.tag_name().name()),
                _ => {}
            }
        }
        found
    }

    // ---- text ----

    fn rpr(&mut self, el: N<'a>) -> RPr {
        let r = RPr {
            size: num(el, "sz").map(|v| v / 100.0 * 2.0),
            bold: flag(el, "b"),
            italic: flag(el, "i"),
            underline: el.attribute("u").map(|u| u != "none"),
            strike: el.attribute("strike").map(|s| s != "noStrike"),
            caps: el.attribute("cap").map(|c| c == "all"),
            spacing: num(el, "spc").map(|v| v / 100.0),
            baseline: num(el, "baseline").map(|v| v / 1000.0),
            color: child(el, "solidFill").and_then(|f| self.color_in(f, None)),
            font: child(el, "latin").and_then(|l| l.attribute("typeface")).map(str::to_string),
        };
        if el.attribute("cap") == Some("small") {
            self.lose(LossKind::Approximated, "small capitals", "drawn as lower case");
        }
        if child(el, "hlinkClick").is_some() {
            self.lose(LossKind::Dropped, "hyperlink", "links are kept as plain text");
        }
        if child(el, "effectLst").is_some() || child(el, "ln").is_some() || child(el, "gradFill").is_some() {
            self.lose(LossKind::Dropped, "text effect", "outlines, gradients and shadows on text");
        }
        r
    }

    fn spacing(el: N<'a>, name: &str) -> Option<Sp> {
        let s = child(el, name)?;
        if let Some(p) = child(s, "spcPct") {
            return Some(Sp::Pct(num(p, "val")? / 100_000.0));
        }
        child(s, "spcPts").and_then(|p| num(p, "val")).map(|v| Sp::Pts(v / 100.0 * 2.0))
    }

    fn ppr(&mut self, el: N<'a>) -> PPr {
        let mut p = PPr {
            marl: px(el, "marL"),
            indent: px(el, "indent"),
            algn: el.attribute("algn").map(|a| match a {
                "ctr" => Align::Center,
                "r" => Align::Right,
                _ => Align::Left,
            }),
            line: Self::spacing(el, "lnSpc"),
            before: Self::spacing(el, "spcBef"),
            after: Self::spacing(el, "spcAft"),
            ..Default::default()
        };
        let mut symbol_font = false;
        for c in el.children().filter(Node::is_element) {
            match c.tag_name().name() {
                "buFont" => symbol_font = c.attribute("typeface").is_some_and(|f| ["wingdings", "webdings", "symbol"].iter().any(|s| f.to_ascii_lowercase().starts_with(s))),
                "buNone" => p.bullet = Some(Bullet::None),
                "buChar" => {
                    let mark = c.attribute("char").and_then(|s| s.chars().next()).unwrap_or('•').to_string();
                    p.bullet = Some(Bullet::Char(self.drawable(&mark)));
                }
                "buAutoNum" => {
                    let plain = c.attribute("type").is_none_or(|t| t == "arabicPeriod") && c.attribute("startAt").is_none_or(|s| s == "1");
                    p.bullet = Some(Bullet::Number(!plain));
                }
                "buBlip" => {
                    self.lose(LossKind::Approximated, "picture bullet", "drawn as a round bullet");
                    p.bullet = Some(Bullet::Char(String::from("•")));
                }
                "buClr" => p.bullet_color = self.color_in(c, None),
                "defRPr" => p.r = self.rpr(c),
                _ => {}
            }
        }
        if let Some(Bullet::Char(c)) = &mut p.bullet
            && (symbol_font || c.chars().any(|ch| ('\u{E000}'..='\u{F8FF}').contains(&ch)))
        {
            self.lose(LossKind::Approximated, "symbol bullet", "bullets from a symbol font are drawn as round bullets");
            *c = String::from("•");
        }
        p
    }

    /// The nine levels a list style such as `a:lstStyle` or `p:bodyStyle` sets, laid over `levels`.
    fn overlay(&mut self, levels: &mut Levels, list: N<'a>) {
        for (i, level) in levels.iter_mut().enumerate() {
            if let Some(el) = child(list, &format!("lvl{}pPr", i + 1)) {
                let p = self.ppr(el);
                level.over(&p);
            }
        }
    }

    fn base_levels(&mut self, default_style: Option<N<'a>>) -> Levels {
        let mut levels: Levels = Default::default();
        if let Some(d) = default_style {
            self.overlay(&mut levels, d);
        }
        let tx1 = self.env().scheme("tx1");
        levels.iter_mut().filter(|l| l.r.color.is_none()).for_each(|l| l.r.color = tx1);
        levels
    }

    fn body_props(&self, nodes: &[N<'a>]) -> (Body, f64, f64) {
        let mut b = Body::default();
        let (mut scale, mut reduction) = (1.0, 0.0);
        for n in nodes {
            for (i, name) in ["lIns", "tIns", "rIns", "bIns"].iter().enumerate() {
                if let Some(v) = px(*n, name) {
                    b.inset[i] = Some(v);
                }
            }
            if let Some(a) = n.attribute("anchor") {
                b.anchor = Some(match a {
                    "ctr" => Anchor::Middle,
                    "b" => Anchor::Bottom,
                    _ => Anchor::Top,
                });
            }
            if let Some(w) = n.attribute("wrap") {
                b.wrap = Some(w != "none");
            }
            if let Some(fit) = child(*n, "normAutofit") {
                scale = num(fit, "fontScale").map_or(1.0, |v| v / 100_000.0);
                reduction = num(fit, "lnSpcReduction").map_or(0.0, |v| v / 100_000.0);
            }
        }
        (b, scale, reduction)
    }

    /// The text of a `txBody`, with every paragraph's inherited values worked out.
    fn text(&mut self, tx: N<'a>, levels: &Levels, bodies: &[N<'a>]) -> Option<Text> {
        let (body, scale, reduction) = self.body_props(bodies);
        if bodies.iter().any(|b| b.attribute("vert").is_some_and(|v| v != "horz")) {
            self.lose(LossKind::Dropped, "vertical text", "text written top to bottom is set across");
        }
        if bodies.iter().any(|b| child(*b, "prstTxWarp").is_some_and(|w| w.attribute("prst").is_some_and(|p| p != "textNoShape"))) {
            self.lose(LossKind::Dropped, "text warp", "word art shapes are set as plain text");
        }
        if bodies.iter().any(|b| num(*b, "numCol").is_some_and(|n| n > 1.0)) {
            self.lose(LossKind::Dropped, "text columns", "text in columns is set in one");
        }
        let minor = self.env().minor.clone();
        let default_size = levels[0].r.size.unwrap_or(36.0);
        let mut paras = Vec::new();
        for p in children(tx, "p") {
            let ppr_el = child(p, "pPr");
            let own = ppr_el.map(|e| self.ppr(e)).unwrap_or_default();
            let level = ppr_el.and_then(|e| num(e, "lvl")).map_or(0, |l| (l as usize).min(8));
            let mut eff = levels[level].clone();
            eff.over(&own);
            let mut runs: Vec<Run> = Vec::new();
            let push = |runs: &mut Vec<Run>, text: String, style: RunStyle| match runs.last_mut() {
                Some(last) if last.style == style => last.text.push_str(&text),
                _ => runs.push(Run { text, style }),
            };
            for c in p.children().filter(Node::is_element) {
                let (text, rpr_el) = match c.tag_name().name() {
                    "r" => (child(c, "t").and_then(|t| t.text()).unwrap_or("").to_string(), child(c, "rPr")),
                    "br" => (String::from("\n"), child(c, "rPr")),
                    "fld" => {
                        let slide_number = c.attribute("type") == Some("slidenum");
                        let cached = child(c, "t").and_then(|t| t.text()).unwrap_or("").to_string();
                        (if slide_number { SLIDE_NUMBER.to_string() } else { cached }, child(c, "rPr"))
                    }
                    _ => continue,
                };
                let mut r = eff.r.clone();
                if let Some(e) = rpr_el {
                    let own_r = self.rpr(e);
                    r.over(&own_r);
                }
                let mut style = self.run_style(&r, default_size, &minor, scale);
                if text == "\n" {
                    style.underline = false;
                }
                push(&mut runs, self.drawable(&text.replace('\t', "    ")), style);
            }
            let end = child(p, "endParaRPr").map(|e| self.rpr(e));
            let mut size = eff.r.size.unwrap_or(default_size) * scale;
            if let Some(s) = end.and_then(|e| e.size) {
                size = s * scale;
            }
            let biggest = runs.iter().map(|r| r.style.size).fold(0.0, f64::max);
            let line_size = if biggest > 0.0 { biggest } else { size };
            let leading = match eff.line {
                None => NATURAL_LEADING,
                Some(Sp::Pct(f)) => (f - reduction) * NATURAL_LEADING,
                Some(Sp::Pts(px)) => px / line_size,
            };
            let spacing = |s: Option<Sp>| match s {
                None => 0.0,
                Some(Sp::Pct(f)) => f * line_size * NATURAL_LEADING,
                Some(Sp::Pts(px)) => px,
            };
            let marl = eff.marl.unwrap_or(0.0);
            let indent = eff.indent.unwrap_or(0.0);
            let bullet = eff.bullet.clone().unwrap_or(Bullet::None);
            let has_text = runs.iter().any(|r| !r.text.trim().is_empty());
            paras.push(Para {
                runs,
                align: eff.algn.unwrap_or(Align::Left),
                level,
                bullet: if has_text { bullet } else { Bullet::None },
                bullet_color: eff.bullet_color,
                text_x: marl,
                marker_x: marl + indent,
                leading,
                before: spacing(eff.before),
                after: spacing(eff.after),
                size: line_size,
            });
        }
        if paras.iter().all(|p| p.runs.iter().all(|r| r.text.trim().is_empty())) {
            return None;
        }
        let inset = [body.inset[0].unwrap_or(14.4), body.inset[1].unwrap_or(7.2), body.inset[2].unwrap_or(14.4), body.inset[3].unwrap_or(7.2)];
        Some(Text { paras, inset, anchor: body.anchor.unwrap_or(Anchor::Top), wrap: body.wrap.unwrap_or(true) })
    }

    fn run_style(&mut self, r: &RPr, default_size: f64, minor: &str, scale: f64) -> RunStyle {
        let mut size = r.size.unwrap_or(default_size) * scale;
        if r.baseline.is_some_and(|b| b != 0.0) {
            self.lose(LossKind::Approximated, "superscript and subscript", "drawn smaller, on the line");
            size *= 0.65;
        }
        let em = r.spacing.map_or(0.0, |pt| pt * 2.0 / size.max(1.0));
        RunStyle {
            size,
            bold: r.bold.unwrap_or(false),
            italic: r.italic.unwrap_or(false),
            underline: r.underline.unwrap_or(false),
            strike: r.strike.unwrap_or(false),
            upper: r.caps.unwrap_or(false),
            color: r.color.unwrap_or(Color::BLACK),
            font: self.font_name(r.font.as_deref().unwrap_or("+mn-lt"), minor),
            tracking: (em * 1000.0).round() / 1000.0,
        }
    }

    // ---- shapes ----

    fn xform_rect(&self, xfrm: N<'a>, t: &Xform) -> Option<(f64, f64, f64, f64)> {
        let off = child(xfrm, "off")?;
        let ext = child(xfrm, "ext")?;
        let (x, y) = ((num(off, "x")? - t.ox) * t.sx / EMU, (num(off, "y")? - t.oy) * t.sy / EMU);
        Some((x, y, num(ext, "cx")? * t.sx / EMU, num(ext, "cy")? * t.sy / EMU))
    }

    fn find_ph(tree: Option<N<'a>>, ph: N<'a>) -> Option<N<'a>> {
        let tree = tree?;
        fn group(t: Option<&str>) -> &str {
            match t {
                Some("title" | "ctrTitle") => "title",
                Some("body" | "subTitle" | "obj") | None => "body",
                Some(other) => other,
            }
        }
        let sps: Vec<(N<'a>, N<'a>)> = children(tree, "sp").filter_map(|sp| Some((sp, child(child(child(sp, "nvSpPr")?, "nvPr")?, "ph")?))).collect();
        let (ty, idx) = (ph.attribute("type"), ph.attribute("idx"));
        if let Some(i) = idx
            && let Some((sp, _)) = sps.iter().find(|(_, p)| p.attribute("idx") == Some(i) && group(p.attribute("type")) == group(ty))
        {
            return Some(*sp);
        }
        sps.iter()
            .find(|(_, p)| p.attribute("type") == ty && (idx.is_none() || p.attribute("idx").is_none()))
            .or_else(|| sps.iter().find(|(_, p)| group(p.attribute("type")) == group(ty)))
            .map(|(sp, _)| *sp)
    }

    /// The placeholder a slide's placeholder takes its place, text style and looks from: the layout's, then the master's.
    fn chain(&self, ph: N<'a>, sc: &Scope<'a>) -> (Option<N<'a>>, Option<N<'a>>) {
        let layout_sp = Self::find_ph(sc.layout, ph);
        let master_ph = layout_sp.and_then(|sp| child(child(child(sp, "nvSpPr")?, "nvPr")?, "ph")).unwrap_or(ph);
        (layout_sp, Self::find_ph(sc.master, master_ph))
    }

    fn shapes(&mut self, tree: N<'a>, sc: &Scope<'a>, t: Xform, decoration: bool) -> Vec<Shape> {
        let mut out = Vec::new();
        for el in tree.children().filter(Node::is_element) {
            match el.tag_name().name() {
                "sp" => out.extend(self.sp(el, sc, &t, decoration)),
                "cxnSp" => out.extend(self.cxn(el, sc, &t)),
                "pic" => out.extend(self.pic(el, sc, &t)),
                "grpSp" => out.extend(self.group(el, sc, &t, decoration)),
                "graphicFrame" => out.extend(self.frame(el, sc, &t)),
                "AlternateContent" => {
                    let pick = child(el, "Fallback").or_else(|| child(el, "Choice"));
                    if let Some(p) = pick {
                        out.extend(self.shapes(p, sc, t, decoration));
                    }
                }
                "nvGrpSpPr" | "grpSpPr" | "extLst" => {}
                other => self.lose(LossKind::Dropped, "shape", format!("`{other}` is not read")),
            }
        }
        out
    }

    fn meta(el: N<'a>, nv: &str) -> (Option<String>, bool, Option<N<'a>>) {
        let nv = child(el, nv);
        let c = nv.and_then(|n| child(n, "cNvPr"));
        let descr = c.and_then(|c| c.attribute("descr")).filter(|d| !d.trim().is_empty()).map(str::to_string);
        let hidden = c.is_some_and(|c| flag(c, "hidden") == Some(true));
        let ph = nv.and_then(|n| child(n, "nvPr")).and_then(|p| child(p, "ph"));
        (descr, hidden, ph)
    }

    fn style_refs(&mut self, el: N<'a>, rels: &Rels) -> (Fill, LineSpec, Option<Shadow>, Option<Color>) {
        let Some(style) = child(el, "style") else { return (Fill::Inherit, LineSpec::inherit(), None, None) };
        let idx = |n: &str| child(style, n).and_then(|c| num(c, "idx")).unwrap_or(0.0) as usize;
        let colour = |this: &mut Self, n: &str| child(style, n).and_then(|c| this.color_in(c, None));
        let fill_color = colour(self, "fillRef");
        let line_color = colour(self, "lnRef");
        let effect_color = colour(self, "effectRef");
        let font_color = colour(self, "fontRef");
        let fill = if child(style, "fillRef").is_some() { self.theme_fill(idx("fillRef"), fill_color, rels) } else { Fill::Inherit };
        let line = if child(style, "lnRef").is_some() { self.theme_line(idx("lnRef"), line_color, rels) } else { LineSpec::inherit() };
        let shadow = match idx("effectRef") {
            0 => None,
            n => {
                let theme = self.env().theme;
                descendant(theme, "effectStyleLst").and_then(|l| l.children().filter(Node::is_element).nth(n - 1)).and_then(|e| child(e, "effectLst")).and_then(|l| self.effects(l, effect_color))
            }
        };
        (fill, line, shadow, font_color)
    }

    fn sp(&mut self, sp: N<'a>, sc: &Scope<'a>, t: &Xform, decoration: bool) -> Option<Shape> {
        let (descr, hidden, ph) = Self::meta(sp, "nvSpPr");
        if hidden || (decoration && ph.is_some()) {
            return None;
        }
        let sppr = child(sp, "spPr");
        let (layout_sp, master_sp) = ph.map_or((None, None), |p| self.chain(p, sc));
        let sppr_chain: Vec<N<'a>> = [Some(sp), layout_sp, master_sp].into_iter().flatten().filter_map(|s| child(s, "spPr")).collect();
        let rect = sppr_chain.iter().find_map(|s| child(*s, "xfrm").and_then(|x| (child(x, "off").is_some() && child(x, "ext").is_some()).then_some(x)));
        let xfrm = rect?;
        // A placeholder inherits its box from the layout, in slide coordinates, not from the group it is in.
        let (x, y, w, h) = if sppr.and_then(|s| child(s, "xfrm")) == Some(xfrm) { self.xform_rect(xfrm, t)? } else { self.xform_rect(xfrm, &Xform { ox: 0.0, oy: 0.0, sx: 1.0, sy: 1.0 })? };
        let (mut rotate, flip_h, flip_v) = (num(xfrm, "rot").unwrap_or(0.0) / 60_000.0, flag(xfrm, "flipH") == Some(true), flag(xfrm, "flipV") == Some(true));
        let (mut x, mut y, mut w, mut h) = (x, y, w, h);
        // A diagram's shape turned a quarter, with its text turned back, is the same box the other way round.
        let text_turn = child(sp, "txXfrm").map(|t| num(t, "rot").unwrap_or(0.0) / 60_000.0);
        if let Some(turn) = text_turn
            && (rotate.rem_euclid(180.0) - 90.0).abs() < 1.0
            && (rotate + turn).rem_euclid(360.0).min(360.0 - (rotate + turn).rem_euclid(360.0)) < 1.0
        {
            (x, y, w, h) = (x + w / 2.0 - h / 2.0, y + h / 2.0 - w / 2.0, h, w);
            rotate = 0.0;
        }

        let rels = sc.rels.clone();
        // A placeholder without a style of its own takes its layout's, then its master's.
        let style_from = [Some(sp), layout_sp, master_sp].into_iter().flatten().find(|s| child(*s, "style").is_some()).unwrap_or(sp);
        let (style_fill, style_line, style_shadow, font_color) = self.style_refs(style_from, &rels);
        let mut fill = Fill::Inherit;
        let mut line = LineSpec::inherit();
        let mut shadow_node = None;
        for s in &sppr_chain {
            fill = fill.or(self.fill_in(*s, &rels, None));
            if let Some(ln) = child(*s, "ln") {
                let l = self.line_el(ln, &rels, None);
                line = line.over(l);
            }
            shadow_node = shadow_node.or(child(*s, "effectLst"));
        }
        let fill = fill.or(style_fill);
        let line = line.over(style_line);
        let shadow = match shadow_node {
            Some(list) => self.effects(list, None),
            None => style_shadow,
        };

        let filled = matches!(fill, Fill::Paint(_));
        let geom_node = sppr_chain.iter().find_map(|s| child(*s, "prstGeom").or_else(|| child(*s, "custGeom")));
        let geom = match geom_node {
            Some(g) if g.tag_name().name() == "custGeom" => {
                let ext = child(xfrm, "ext");
                let (cx, cy) = ext.map_or((1.0, 1.0), |e| (num(e, "cx").unwrap_or(1.0), num(e, "cy").unwrap_or(1.0)));
                let paths = geom::custom(g, cx, cy, filled);
                // A free-form box is written as the box it is; corners of different radii only where not flipped.
                let even = |g: &Geom| !matches!(g, Geom::Round(r) if r.iter().any(|k| (k - r[0]).abs() > 0.05));
                let picture = matches!(fill, Fill::Paint(Paint::Image { .. }));
                match geom::boxy(&paths, w, h) {
                    _ if paths.is_empty() => Geom::Rect,
                    Some(g) if even(&g) || !(flip_h || flip_v) => g,
                    // A photo can only be cut to a box, so a roundish outline round it is the ellipse it was meant to be.
                    None if picture && geom::roughly_ellipse(&paths) => Geom::Ellipse,
                    _ => Geom::Poly(paths),
                }
            }
            Some(g) => {
                let name = g.attribute("prst").unwrap_or("rect");
                let adj: HashMap<String, f64> = child(g, "avLst").into_iter().flat_map(|l| children(l, "gd")).filter_map(|gd| Some((gd.attribute("name")?.to_string(), gd.attribute("fmla")?.strip_prefix("val ")?.trim().parse().ok()?))).collect();
                geom::preset(name, &adj, w, h).unwrap_or_else(|| {
                    self.lose(LossKind::Approximated, "shape", format!("`{name}` was drawn as a rectangle"));
                    Geom::Rect
                })
            }
            None => Geom::Rect,
        };

        let mut text = None;
        if let Some(tx) = child(sp, "txBody") {
            let mut levels = self.default_levels.clone();
            if let Some(c) = font_color {
                levels.iter_mut().for_each(|l| l.r.color = Some(c));
            }
            if let (Some(p), Some(styles)) = (ph, sc.styles) {
                let style = match p.attribute("type") {
                    Some("title" | "ctrTitle") => "titleStyle",
                    Some("dt" | "ftr" | "sldNum") => "otherStyle",
                    _ => "bodyStyle",
                };
                if let Some(s) = child(styles, style) {
                    self.overlay(&mut levels, s);
                }
            }
            for s in [master_sp, layout_sp, Some(sp)].into_iter().flatten() {
                if let Some(lst) = child(s, "txBody").and_then(|b| child(b, "lstStyle")) {
                    self.overlay(&mut levels, lst);
                }
            }
            let bodies: Vec<N<'a>> = [master_sp, layout_sp, Some(sp)].into_iter().flatten().filter_map(|s| child(child(s, "txBody")?, "bodyPr")).collect();
            text = self.text(tx, &levels, &bodies);
        }
        let stroke = self.stroke(line);
        let fill = fill.paint();
        if ph.is_some() && text.is_none() && fill.is_none() && stroke.is_none() {
            return None;
        }
        if text.is_none() && fill.is_none() && stroke.is_none() && shadow.is_none() && !matches!(geom, Geom::Poly(_)) {
            return None;
        }
        Some(Shape { descr, x, y, w, h, rotate, flip_h, flip_v, geom, fill, stroke, shadow, text })
    }

    fn cxn(&mut self, el: N<'a>, sc: &Scope<'a>, t: &Xform) -> Option<Shape> {
        let (descr, hidden, _) = Self::meta(el, "nvCxnSpPr");
        let sppr = child(el, "spPr")?;
        if hidden {
            return None;
        }
        let xfrm = child(sppr, "xfrm")?;
        let (x, y, w, h) = self.xform_rect(xfrm, t)?;
        let rels = sc.rels.clone();
        let (_, style_line, style_shadow, _) = self.style_refs(el, &rels);
        let own = child(sppr, "ln").map_or(LineSpec::inherit(), |l| self.line_el(l, &rels, None));
        let stroke = self.stroke(own.over(style_line));
        let name = child(sppr, "prstGeom").and_then(|g| g.attribute("prst")).unwrap_or("line");
        let geom = geom::preset(name, &HashMap::new(), w, h).unwrap_or(Geom::Line);
        let shadow = child(sppr, "effectLst").map_or(style_shadow, |l| self.effects(l, None));
        Some(Shape { descr, x, y, w, h, rotate: num(xfrm, "rot").unwrap_or(0.0) / 60_000.0, flip_h: flag(xfrm, "flipH") == Some(true), flip_v: flag(xfrm, "flipV") == Some(true), geom, fill: None, stroke, shadow, text: None })
    }

    fn pic(&mut self, el: N<'a>, sc: &Scope<'a>, t: &Xform) -> Option<Shape> {
        let (descr, hidden, ph) = Self::meta(el, "nvPicPr");
        if hidden {
            return None;
        }
        let sppr = child(el, "spPr")?;
        // A picture placeholder without a box of its own sits in its layout's.
        let (own, inherited) = (child(sppr, "xfrm"), ph.map(|p| self.chain(p, sc)));
        let from_layout = inherited.and_then(|(l, m)| [l, m].into_iter().flatten().find_map(|s| child(child(s, "spPr")?, "xfrm")));
        let xfrm = own.or(from_layout)?;
        let (x, y, w, h) = self.xform_rect(xfrm, if own.is_some() { t } else { &Xform { ox: 0.0, oy: 0.0, sx: 1.0, sy: 1.0 } })?;
        let rels = sc.rels.clone();
        let blip_fill = child(el, "blipFill")?;
        let blip = child(blip_fill, "blip")?;
        let alpha = child(blip, "alphaModFix").and_then(|a| num(a, "amt")).map_or(1.0, |v| v / 100_000.0);
        if ["duotone", "lum", "biLevel", "grayscl", "clrChange"].iter().any(|n| child(blip, n).is_some()) {
            self.lose(LossKind::Dropped, "picture adjustment", "colour changes to a picture are not applied");
        }
        let crop = child(blip_fill, "srcRect").map_or([0.0; 4], |s| ["l", "t", "r", "b"].map(|k| num(s, k).unwrap_or(0.0) / 100_000.0));
        let (rotate, flip_h, flip_v) = (num(xfrm, "rot").unwrap_or(0.0) / 60_000.0, flag(xfrm, "flipH") == Some(true), flag(xfrm, "flipV") == Some(true));
        if flip_h || flip_v {
            self.lose(LossKind::Dropped, "flipped picture", "a mirrored picture is drawn the right way round");
        }
        let (_, style_line, _, _) = self.style_refs(el, &rels);
        let own = child(sppr, "ln").map_or(LineSpec::inherit(), |l| self.line_el(l, &rels, None));
        let stroke = self.stroke(own.over(style_line));
        let shadow = child(sppr, "effectLst").and_then(|l| self.effects(l, None));
        let radius = match child(sppr, "prstGeom") {
            Some(g) => {
                let name = g.attribute("prst").unwrap_or("rect");
                let adj: HashMap<String, f64> = child(g, "avLst").into_iter().flat_map(|l| children(l, "gd")).filter_map(|gd| Some((gd.attribute("name")?.to_string(), gd.attribute("fmla")?.strip_prefix("val ")?.trim().parse().ok()?))).collect();
                match geom::preset(name, &adj, w, h) {
                    Some(Geom::Round(r)) => r[0],
                    Some(Geom::Ellipse) => w.min(h) / 2.0,
                    Some(Geom::Rect) | None => 0.0,
                    Some(_) => {
                        self.lose(LossKind::Approximated, "picture shape", format!("`{name}` was drawn as a plain picture"));
                        0.0
                    }
                }
            }
            None => 0.0,
        };
        let target = rid(blip, "embed").and_then(|id| rels.get(id)).map(|r| r.target.clone());
        let geom = match target.and_then(|p| self.media_for(&p)) {
            Some(media) => Geom::Picture(Picture { media, crop, radius, alpha }),
            None => Geom::Frame(String::from("picture")),
        };
        Some(Shape { descr, x, y, w, h, rotate, flip_h: false, flip_v: false, geom, fill: None, stroke, shadow, text: None })
    }

    fn group(&mut self, el: N<'a>, sc: &Scope<'a>, t: &Xform, decoration: bool) -> Option<Shape> {
        let (descr, hidden, _) = Self::meta(el, "nvGrpSpPr");
        let props = child(el, "grpSpPr")?;
        let xfrm = child(props, "xfrm")?;
        if hidden {
            return None;
        }
        let (x, y, w, h) = self.xform_rect(xfrm, t)?;
        let (off, ext) = (child(xfrm, "chOff")?, child(xfrm, "chExt")?);
        let (cw, ch) = (num(ext, "cx")?.max(1.0), num(ext, "cy")?.max(1.0));
        let inner = Xform { ox: num(off, "x")?, oy: num(off, "y")?, sx: w * EMU / cw, sy: h * EMU / ch };
        if flag(xfrm, "flipH") == Some(true) || flag(xfrm, "flipV") == Some(true) {
            self.lose(LossKind::Dropped, "flipped group", "a mirrored group is drawn the right way round");
        }
        if self.nesting >= 32 {
            self.lose(LossKind::Dropped, "group", "groups inside groups more than 32 deep are not read");
            return None;
        }
        self.nesting += 1;
        let kids = self.shapes(el, sc, inner, decoration);
        self.nesting -= 1;
        if kids.is_empty() {
            return None;
        }
        Some(Shape { descr, x, y, w, h, rotate: num(xfrm, "rot").unwrap_or(0.0) / 60_000.0, flip_h: false, flip_v: false, geom: Geom::Group(kids), fill: None, stroke: None, shadow: None, text: None })
    }

    fn frame(&mut self, el: N<'a>, sc: &Scope<'a>, t: &Xform) -> Option<Shape> {
        let (descr, hidden, _) = Self::meta(el, "nvGraphicFramePr");
        if hidden {
            return None;
        }
        let xfrm = child(el, "xfrm")?;
        let (x, y, w, h) = self.xform_rect(xfrm, t)?;
        let data = child(child(el, "graphic")?, "graphicData")?;
        let uri = data.attribute("uri").unwrap_or("");
        let kind = uri.rsplit('/').next().unwrap_or("");
        let geom = match kind {
            "table" => Geom::Table(child(data, "tbl").and_then(|tbl| self.table(tbl, sc))?),
            "chart" => {
                self.lose(LossKind::Dropped, "chart", "a chart is drawn as a labelled frame");
                Geom::Frame(String::from("chart"))
            }
            "ole" | "oleObj" => {
                self.lose(LossKind::Dropped, "embedded object", "an embedded object is drawn as a labelled frame");
                Geom::Frame(String::from("object"))
            }
            "diagram" => match self.diagram(data, sc) {
                Some(kids) => {
                    self.lose(LossKind::Approximated, "SmartArt", "a diagram is kept as the shapes PowerPoint drew for it, no longer a diagram");
                    Geom::Group(kids)
                }
                None => {
                    self.lose(LossKind::Dropped, "SmartArt", "a diagram without its drawing is a labelled frame");
                    Geom::Frame(String::from("diagram"))
                }
            },
            other => {
                self.lose(LossKind::Dropped, "frame", format!("content of type `{other}` is not read"));
                Geom::Frame(String::from(other))
            }
        };
        Some(Shape { descr, x, y, w, h, rotate: 0.0, flip_h: false, flip_v: false, geom, fill: None, stroke: None, shadow: None, text: None })
    }

    /// The shapes PowerPoint saved with a SmartArt diagram, from the frame's own corner.
    fn diagram(&mut self, data: N<'a>, sc: &Scope<'a>) -> Option<Vec<Shape>> {
        let model = sc.rels.get(rid(child(data, "relIds")?, "dm")?)?.target.clone();
        let drawing_id = self.doc(&model)?.descendants().find(|d| d.is_element() && d.tag_name().name() == "dataModelExt")?.attribute("relId")?;
        let drawing = sc.rels.get(drawing_id)?.target.clone();
        let tree = child(self.doc(&drawing)?.root_element(), "spTree")?;
        let inner = Scope { rels: self.rels(&drawing), ..Default::default() };
        let kids = self.shapes(tree, &inner, Xform { ox: 0.0, oy: 0.0, sx: 1.0, sy: 1.0 }, false);
        (!kids.is_empty()).then_some(kids)
    }

    // ---- tables ----

    fn table_style(&mut self, id: &str) -> Option<Rc<TableStyle>> {
        if let Some(s) = self.styles.get(id) {
            return Some(s.clone());
        }
        let found = self.doc("ppt/tableStyles.xml").and_then(|d| d.root_element().children().find(|c| c.has_tag_name("tblStyle") && c.attribute("styleId") == Some(id)));
        let style = match found {
            Some(node) => self.read_table_style(node),
            None if id == MEDIUM_STYLE_2_ID => {
                let built_in = BUILT_IN_TABLE_STYLE.get_or_init(|| Document::parse(MEDIUM_STYLE_2).expect("the built-in table style is well formed"));
                self.read_table_style(built_in.root_element())
            }
            None => return None,
        };
        let rc = Rc::new(style);
        self.styles.insert(id.to_string(), rc.clone());
        Some(rc)
    }

    fn read_table_style(&mut self, node: N<'a>) -> TableStyle {
        let mut parts = HashMap::new();
        for part in node.children().filter(Node::is_element) {
            let name = part.tag_name().name().to_string();
            let mut p = TablePart::default();
            if let Some(tx) = child(part, "tcTxStyle") {
                p.bold = flag(tx, "b");
                p.color = self.color_in(tx, None);
            }
            if let Some(fill) = child(part, "tcStyle").and_then(|s| child(s, "fill")) {
                p.fill = self.fill_in(fill, &Rels::new(), None);
            }
            parts.insert(name, p);
        }
        TableStyle { parts }
    }

    fn table(&mut self, tbl: N<'a>, sc: &Scope<'a>) -> Option<Table> {
        let rels = sc.rels.clone();
        let columns: Vec<f64> = child(tbl, "tblGrid").into_iter().flat_map(|g| children(g, "gridCol")).map(|c| px(c, "w").unwrap_or(0.0)).collect();
        if columns.is_empty() {
            return None;
        }
        let props = child(tbl, "tblPr");
        let on = |name: &str| props.and_then(|p| flag(p, name)).unwrap_or(false);
        let (first_row, last_row, first_col, last_col, band_row, band_col) = (on("firstRow"), on("lastRow"), on("firstCol"), on("lastCol"), on("bandRow"), on("bandCol"));
        let style = match props.and_then(|p| child(p, "tableStyleId")).and_then(|s| s.text()).map(str::trim) {
            Some(id) => {
                let s = self.table_style(id);
                if s.is_none() {
                    self.lose(LossKind::Approximated, "table style", format!("style {id} is not known: its fills are missing"));
                }
                s
            }
            None => None,
        };
        let row_els: Vec<N<'a>> = children(tbl, "tr").collect();
        let mut rows = Vec::new();
        let levels0 = self.default_levels.clone();
        for (ri, tr) in row_els.iter().enumerate() {
            let cell_els: Vec<N<'a>> = children(*tr, "tc").collect();
            let mut cells = Vec::new();
            for (ci, tc) in cell_els.iter().enumerate() {
                let pr = child(*tc, "tcPr");
                let mut span = (num(*tc, "gridSpan").unwrap_or(1.0) as usize, num(*tc, "rowSpan").unwrap_or(1.0) as usize);
                if flag(*tc, "hMerge") == Some(true) || flag(*tc, "vMerge") == Some(true) {
                    span = (0, 0);
                } else if span.0 > 1 || span.1 > 1 {
                    self.lose(LossKind::Approximated, "merged cells", "the text of a merged cell sits in its first cell");
                }
                let mut fill = Fill::Inherit;
                let mut text_color = None;
                let mut bold = None;
                if let Some(style) = &style {
                    let mut apply = |name: &str| {
                        if let Some(p) = style.parts.get(name) {
                            if p.fill != Fill::Inherit {
                                fill = p.fill.clone();
                            }
                            text_color = p.color.or(text_color);
                            bold = p.bold.or(bold);
                        }
                    };
                    apply("wholeTbl");
                    let data_row = ri as isize - first_row as isize;
                    if band_row && data_row >= 0 {
                        apply(if data_row % 2 == 0 { "band1H" } else { "band2H" });
                    }
                    if band_col && (ci as isize - first_col as isize) >= 0 {
                        apply(if (ci - first_col as usize).is_multiple_of(2) { "band1V" } else { "band2V" });
                    }
                    if first_col && ci == 0 {
                        apply("firstCol");
                    }
                    if last_col && ci == cell_els.len() - 1 {
                        apply("lastCol");
                    }
                    if last_row && ri == row_els.len() - 1 {
                        apply("lastRow");
                    }
                    if first_row && ri == 0 {
                        apply("firstRow");
                    }
                }
                if let Some(p) = pr {
                    fill = self.fill_in(p, &rels, None).or(fill);
                }
                let mut levels = levels0.clone();
                for l in levels.iter_mut() {
                    if text_color.is_some() {
                        l.r.color = text_color;
                    }
                    if bold.is_some() {
                        l.r.bold = bold;
                    }
                }
                let inset = [px_attr(pr, "marL", 14.4), px_attr(pr, "marT", 7.2), px_attr(pr, "marR", 14.4), px_attr(pr, "marB", 7.2)];
                let anchor = match pr.and_then(|p| p.attribute("anchor")) {
                    Some("ctr") => Anchor::Middle,
                    Some("b") => Anchor::Bottom,
                    _ => Anchor::Top,
                };
                let bottom = pr.and_then(|p| child(p, "lnB")).map(|l| self.line_el(l, &rels, None)).and_then(|l| self.stroke(l));
                let text = child(*tc, "txBody").and_then(|tx| self.text(tx, &levels, &[]));
                let text = text.map(|mut t| {
                    t.inset = inset;
                    t
                });
                cells.push(Cell { text, fill: fill.paint(), bottom, anchor, inset, span });
            }
            rows.push((px(*tr, "h").unwrap_or(0.0), cells));
        }
        Some(Table { columns, rows })
    }

    // ---- notes ----

    fn notes(&mut self, path: &str) -> Vec<String> {
        let Some(doc) = self.doc(path) else { return Vec::new() };
        let Some(tree) = child(doc.root_element(), "cSld").and_then(|c| child(c, "spTree")) else { return Vec::new() };
        let mut out = Vec::new();
        for sp in children(tree, "sp") {
            let is_body = child(sp, "nvSpPr").and_then(|n| child(n, "nvPr")).and_then(|n| child(n, "ph")).is_some_and(|p| p.attribute("type") == Some("body"));
            if !is_body {
                continue;
            }
            let Some(tx) = child(sp, "txBody") else { continue };
            for p in children(tx, "p") {
                let text: String = p.children().filter(Node::is_element).map(|c| match c.tag_name().name() {
                    "r" | "fld" => child(c, "t").and_then(|t| t.text()).unwrap_or("").to_string(),
                    "br" => String::from(" "),
                    _ => String::new(),
                }).collect();
                out.push(text);
            }
        }
        while out.last().is_some_and(|l| l.trim().is_empty()) {
            out.pop();
        }
        out
    }
}

fn px_attr(n: Option<N>, name: &str, default: f64) -> f64 {
    n.and_then(|n| px(n, name)).unwrap_or(default)
}

fn descendant<'a>(n: N<'a>, name: &str) -> Option<N<'a>> {
    n.descendants().find(|d| d.is_element() && d.tag_name().name() == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(name: &str) -> Deck {
        let bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pptx").join(name)).expect("a fixture");
        read(&Package::open(&bytes).expect("a package")).expect("a deck")
    }

    fn texts(shape: &Shape) -> Vec<String> {
        shape.text.iter().flat_map(|t| t.paras.iter().map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>())).collect()
    }

    #[test]
    fn python_pptx_deck_theme_geometry_and_placeholders() {
        let d = deck("python-pptx.pptx");
        assert_eq!((d.width, d.height, d.slides.len()), (1440.0, 1080.0, 6));
        assert_eq!(d.scheme.iter().find(|(n, _)| n == "accent1").map(|(_, c)| c.hex()), Some("#4F81BD".to_string()));
        assert_eq!((d.font.as_str(), d.size), ("Calibri", 36.0));
        // The title takes its box from the layout (685800, 2130425 EMU), and its size and alignment from the master.
        let title = &d.slides[0].shapes[0];
        assert_eq!(((title.x * 100.0).round() / 100.0, (title.y * 100.0).round() / 100.0), (108.0, 335.5));
        let t = title.text.as_ref().expect("the title has text");
        assert_eq!((t.paras[0].runs[0].style.size, t.paras[0].align), (88.0, Align::Center));
        assert_eq!(d.slides[0].notes, vec!["Welcome everyone.", "Start with the fleet numbers."]);
    }

    #[test]
    fn python_pptx_deck_lists_tables_groups_pictures_and_looks() {
        let d = deck("python-pptx.pptx");
        let body = d.slides[1].shapes.iter().find(|s| texts(s).first().is_some_and(|t| t.starts_with("Ferries"))).expect("the body");
        let paras = &body.text.as_ref().unwrap().paras;
        assert_eq!(paras.iter().map(|p| p.level).collect::<Vec<_>>(), vec![0, 1, 0]);
        assert!(paras.iter().all(|p| matches!(p.bullet, Bullet::Char(_))), "bullets come from the master's body style");
        assert!(paras[0].text_x > paras[0].marker_x && paras[1].marker_x > paras[0].marker_x);

        let blue = d.slides[2].shapes.iter().find(|s| s.fill == Some(Paint::Solid(Color::rgb(0x1F, 0x4E, 0x79)))).expect("the blue box");
        assert_eq!((blue.x, blue.y, blue.w, blue.h), (72.0, 72.0, 432.0, 216.0));
        let tilted = d.slides[2].shapes.iter().find(|s| s.rotate != 0.0 && s.text.is_some()).expect("the tilted note");
        assert_eq!(tilted.rotate, 345.0);
        let gradient = d.slides[2].shapes.iter().find_map(|s| match &s.fill {
            Some(Paint::Linear { angle, stops }) => Some((*angle, stops.len())),
            _ => None,
        });
        assert_eq!(gradient, Some((180.0, 2)));
        assert!(d.slides[2].shapes.iter().any(|s| s.shadow.as_ref().is_some_and(|sh| (sh.blur - 30.0).abs() < 0.01 && (sh.offset - 12.0).abs() < 0.01)));

        let Geom::Table(table) = &d.slides[3].shapes[0].geom else { panic!("a table") };
        assert_eq!(table.columns, vec![432.0, 216.0, 216.0]);
        assert_eq!(table.rows.len(), 3);
        let accent1 = d.scheme.iter().find(|(n, _)| n == "accent1").unwrap().1;
        assert_eq!(table.rows[0].1[0].fill, Some(Paint::Solid(accent1)), "the header takes the table style's accent fill");
        assert!(table.rows[0].1[0].text.as_ref().unwrap().paras[0].runs[0].style.bold, "and its bold");
        let crop = d.slides[3].shapes.iter().find_map(|s| match &s.geom {
            Geom::Picture(p) if p.crop != [0.0; 4] => Some(p.crop),
            _ => None,
        });
        assert_eq!(crop.map(|c| c.map(|v| (v * 100.0).round())), Some([10.0, 0.0, 30.0, 0.0]));
        let group = d.slides[3].shapes.iter().find_map(|s| match &s.geom {
            Geom::Group(kids) => Some(kids.len()),
            _ => None,
        });
        assert_eq!(group, Some(2));
        assert_eq!(d.media.len(), 1);

        assert_eq!(d.slides[4].fill, Some(Paint::Solid(Color::rgb(0xF7, 0xF3, 0xEA))));
        assert_eq!(d.slides[4].shapes[1].fill, Some(Paint::Solid(Color::rgb(0xB8, 0xCC, 0xE5))), "accent 1 lightened by 60 percent");
    }

    #[test]
    fn powerpoint_deck_master_layout_and_inherited_text() {
        let d = deck("powerpoint.pptx");
        assert_eq!((d.width, d.height, d.slides.len()), (1920.0, 1080.0, 3));
        assert_eq!(d.masters.len(), 1);
        assert_eq!(d.masters[0].len(), 2, "the footer bar and the name over it; the placeholders are not decorations");
        assert_eq!(d.layouts.iter().map(|l| (l.name.as_str(), l.shapes.len())).collect::<Vec<_>>(), vec![("Title Slide", 0), ("Title and Content", 1), ("Blank", 0)]);
        assert_eq!(d.fill, Some(Paint::Solid(d.scheme.iter().find(|(n, _)| n == "lt1").unwrap().1)));
        let slide = &d.slides[1];
        assert_eq!(slide.layout, Some(1));
        let body = slide.shapes.iter().find(|s| texts(s).len() == 4).expect("the body placeholder");
        let paras = &body.text.as_ref().unwrap().paras;
        assert_eq!(paras.iter().map(|p| p.level).collect::<Vec<_>>(), vec![0, 1, 2, 0]);
        assert!(matches!(paras[3].bullet, Bullet::Number(false)));
        assert!(paras[0].runs[0].style.size > paras[1].runs[0].style.size && paras[1].runs[0].style.size > paras[2].runs[0].style.size, "each level is smaller");
        assert_eq!(d.slides[1].notes, vec!["Mention the second harbour."]);
        assert!(slide.shapes.iter().any(|s| texts(s).iter().any(|t| t.contains(SLIDE_NUMBER))), "the slide number field");
        let title = &d.slides[0].shapes[0].text.as_ref().unwrap().paras[0].runs[0].style;
        assert_eq!(title.font, "Georgia", "the title font is the theme's major font");
    }

    #[test]
    fn a_banded_table_row_is_the_themes_accent_lightened() {
        let d = deck("powerpoint.pptx");
        let table = d.slides[2].shapes.iter().find_map(|s| match &s.geom {
            Geom::Table(t) => Some(t),
            _ => None,
        });
        let Some(Paint::Solid(c)) = table.and_then(|t| t.rows[1].1[0].fill.clone()) else { panic!("a banded row") };
        assert!(c.luma() > 0.7 && c.g > c.r, "accent 1 (a teal) lightened: {c:?}");
    }
}
