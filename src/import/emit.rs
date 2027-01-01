//! Writes what the reader found as Tela: a brand library with the theme, and the deck with its shapes in rows and
//! columns where the compiler confirms they land where they were, placed with `at` where not.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use super::color::Color;
use super::flow::{self, Area, Cross, Holding, Kid, Line, Node, Plan, Rect};
use super::model::*;
use super::read::SLIDE_NUMBER;
use super::tidy::Defaults;
use super::Faults;

pub struct Output {
    pub deck: String,
    pub brand: String,
    pub losses: Vec<Loss>,
    /// The drawings written as pictures, by their path under the deck's folder.
    pub media: Vec<(String, Vec<u8>)>,
    /// The text of each slide, as it stands in `deck`.
    pub slides: Vec<String>,
}

/// What the emitter asks of the compiler while it writes.
pub trait Host {
    /// The boxes the compiler lays a deck's elements in, by line, on its first page; nothing when the deck has errors.
    /// It is given the brand library and the deck.
    fn boxes(&mut self, brand: &str, src: &str) -> Option<HashMap<usize, (f32, f32, f32, f32)>>;
    /// What the score finds wrong with the deck's first slide, and how it looks; nothing when the deck has errors.
    fn faults(&mut self, brand: &str, src: &str) -> Option<Faults>;
    /// A self-contained deck of one slide drawn alone on a transparent page as a PNG at twice its size, which later
    /// decks can read as `name`.
    fn draw(&mut self, name: &str, src: &str, w: f64, h: f64) -> Option<Vec<u8>>;
}

/// How far an attempt at a slide may depart from where PowerPoint put things.
#[derive(Clone, Copy)]
struct Looseness {
    /// How far an element may land from where it was and still count as there.
    land: f32,
    /// How far apart edges, centres and gaps may be and still count as the same.
    align: f64,
    holding: Holding,
    /// Whether the insets of a text centred in its shape are left out.
    drop_insets: bool,
}

/// How far an element may land from where it was and still count as there, in an exact copy.
const NEAR: f32 = 2.0;

const EXACT: Looseness = Looseness { land: NEAR, align: flow::TOL, holding: Holding::EXACT, drop_insets: false };

/// The attempts at a tidy slide, the loosest first; the last is the exact copy's own tolerances.
const TIDY: [Looseness; 3] = [
    Looseness { land: 12.0, align: 2.0, holding: Holding { text: 0.6, shape: 0.85 }, drop_insets: true },
    Looseness { land: 6.0, align: 1.0, holding: Holding { text: 0.7, shape: 0.92 }, drop_insets: true },
    EXACT,
];

/// The line height multiple the deck line sets: what PowerPoint's 100% line spacing comes to.
const LEADING: f64 = 1.2;

/// A number as short as it can be written.
fn n(v: f64) -> String {
    let s = format!("{:.2}", if v.abs() < 0.005 { 0.0 } else { v });
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '*' => out.push_str("\\*"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\n' | '\u{b}' => out.push_str("\\n"),
            '\r' => {}
            SLIDE_NUMBER => out.push_str("{slide_number}"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn identifier(name: &str) -> String {
    let mut s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    while s.contains("__") {
        s = s.replace("__", "_");
    }
    s.trim_matches('_').to_string()
}

struct Family {
    name: &'static str,
    weights: &'static [u16],
}

const FAMILIES: [Family; 6] = [
    Family { name: "Inter", weights: &[400, 500, 600, 700, 800, 900] },
    Family { name: "Archivo", weights: &[400, 500, 600, 700, 900] },
    Family { name: "Space Grotesk", weights: &[400, 500, 700] },
    Family { name: "Fraunces", weights: &[300, 400, 600, 900] },
    Family { name: "Instrument Serif", weights: &[400] },
    Family { name: "JetBrains Mono", weights: &[400, 700] },
];

/// The built-in family a face name is: the family's own name, or followed by a weight ("Archivo SemiBold").
fn known_family(face: &str) -> Option<&'static Family> {
    let lower = face.to_ascii_lowercase();
    FAMILIES.iter().find(|k| {
        let name = k.name.to_ascii_lowercase();
        lower.strip_prefix(&name).is_some_and(|rest| rest.is_empty() || (rest.starts_with(' ') && weight_hint(rest).is_some()))
    })
}

fn family_of(face: &str) -> &'static Family {
    if let Some(known) = known_family(face) {
        return known;
    }
    let f = face.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| f.contains(w));
    if has(&["mono", "courier", "consolas", "menlo", "monaco", "lucida console", "typewriter", "source code"]) {
        &FAMILIES[5]
    } else if has(&["times", "georgia", "garamond", "cambria", "palatino", "baskerville", "bookman", "century", "didot", "minion", "constantia", "book antiqua", "caslon", "playfair", "merriweather", "lora"]) || (f.contains("serif") && !f.contains("sans")) {
        &FAMILIES[3]
    } else {
        &FAMILIES[0]
    }
}

fn weight_hint(face: &str) -> Option<u16> {
    let f = face.to_ascii_lowercase();
    [("thin", 100), ("hairline", 100), ("extralight", 200), ("ultralight", 200), ("semibold", 600), ("demibold", 600), ("extrabold", 800), ("light", 300), ("medium", 500), ("black", 900), ("heavy", 900)]
        .iter()
        .find(|(w, _)| f.contains(w))
        .map(|(_, v)| *v)
}

/// What a block of a text box is: paragraphs written as one `text`, or a run of bulleted ones.
enum Block<'p> {
    Text(Vec<&'p Para>),
    List(Vec<&'p Para>),
}

struct Emit<'d, 'h> {
    deck: &'d Deck,
    host: &'h mut dyn Host,
    tidy: bool,
    /// The exact copy of the deck, which a tidy slide is compared with.
    exact: Option<&'h Output>,
    slides: Vec<String>,
    loose: Looseness,
    /// Writing a drawing alone, to be drawn as a picture.
    picturing: bool,
    media: Vec<(String, Vec<u8>)>,
    /// The picture of each drawing written, by the page size and lines that make it.
    drawn: HashMap<String, String>,
    out: String,
    names: Vec<(Color, String)>,
    losses: Vec<Loss>,
    slide: usize,
    base: RunStyle,
    /// The line height multiple the deck line sets.
    leading: f64,
    fonts_seen: HashSet<String>,
    master_names: Vec<String>,
    layout_names: Vec<String>,
    /// Lines written to `out`, and the line of the last element `shape` wrote.
    lines: usize,
    element_line: usize,
    /// What the next element line ends with: where it sits in its row or column.
    tail: String,
    whole: bool,
    /// Whether a text centred in its shape is written without the insets PowerPoint gives it.
    dropping: bool,
    /// Room the next plain text takes on its left, top, right and bottom, in place of a box around it.
    room: [f64; 4],
    /// The room each shape of the slide being written took, so its box is compared without it.
    rooms: Vec<[f64; 4]>,
}

/// Where a shape goes: at its position from its parent's corner, or wherever the flow puts it, at its size.
#[derive(Clone, Copy, PartialEq)]
enum Pos {
    At,
    Flow,
}

/// The deck as Tela; with the exact copy of it in `exact`, a tidy one. `defaults` is the text style the deck line sets, in
/// place of the theme's.
pub fn emit(deck: &Deck, stem: &str, host: &mut dyn Host, exact: Option<&Output>, defaults: Option<&Defaults>) -> Output {
    let mut e = Emit {
        deck,
        host,
        tidy: exact.is_some(),
        exact,
        slides: Vec::new(),
        loose: EXACT,
        picturing: false,
        media: Vec::new(),
        drawn: HashMap::new(),
        out: String::new(),
        names: Vec::new(),
        losses: Vec::new(),
        slide: 0,
        base: RunStyle {
            size: defaults.map_or(deck.size, |d| d.size),
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            upper: false,
            color: defaults.map_or(deck.color, |d| d.color),
            font: defaults.map_or_else(|| deck.font.clone(), |d| d.font.clone()),
            tracking: 0.0,
        },
        leading: defaults.map_or(LEADING, |d| d.leading),
        fonts_seen: HashSet::new(),
        master_names: Vec::new(),
        layout_names: Vec::new(),
        lines: 0,
        element_line: 0,
        tail: String::new(),
        whole: false,
        dropping: false,
        room: [0.0; 4],
        rooms: Vec::new(),
    };
    for (name, c) in &deck.scheme {
        if c.a >= 0.995 && !e.names.iter().any(|(k, _)| k == c) {
            e.names.push((*c, name.clone()));
        }
    }
    let brand = e.brand(stem);
    e.slides(stem, &brand);
    // The pictures of attempts that were left for another are not kept.
    e.media.retain(|(name, _)| e.out.contains(name.as_str()) || brand.contains(name.as_str()));
    Output { deck: e.out, brand, losses: e.losses, media: e.media, slides: e.slides }
}

impl Emit<'_, '_> {
    fn lose(&mut self, kind: LossKind, what: &str, detail: impl Into<String>) {
        let loss = Loss { slide: self.slide, kind, what: what.to_string(), detail: detail.into() };
        if !self.losses.contains(&loss) {
            self.losses.push(loss);
        }
    }

    fn put(&mut self, depth: usize, line: &str) {
        for _ in 0..depth {
            self.out.push_str("  ");
        }
        self.out.push_str(line.trim_end());
        if !line.starts_with("//") {
            self.out.push_str(&std::mem::take(&mut self.tail));
        }
        self.out.push('\n');
        self.lines += 1;
    }

    fn col(&self, c: Color) -> String {
        match self.names.iter().find(|(k, _)| *k == c).filter(|_| !self.picturing) {
            Some((_, name)) => name.clone(),
            None => c.hex(),
        }
    }

    /// A length or position: whole pixels in a tidy deck.
    fn w(&self, v: f64) -> String {
        n(if self.tidy { v.round() } else { v })
    }

    fn paint(&self, p: &Paint) -> String {
        let stops = |s: &[(f64, Color)]| s.iter().map(|(_, c)| self.col(*c)).collect::<Vec<_>>().join(", ");
        match p {
            Paint::Solid(c) => self.col(*c),
            Paint::Linear { angle, stops: s } => format!("gradient({}, {})", n(*angle), stops(s)),
            Paint::Radial { stops: s } => format!("radial({})", stops(s)),
            Paint::Image { .. } => String::from("none"),
        }
    }

    fn face(&mut self, face: &str, bold: bool) -> (&'static str, u16) {
        let fam = family_of(face);
        if self.fonts_seen.insert(face.to_string()) && known_family(face).is_none() {
            self.lose(LossKind::Approximated, "font", format!("`{face}` is drawn in {}", fam.name));
        }
        let want = if bold { 700 } else { weight_hint(face).unwrap_or(400) };
        let got = *fam.weights.iter().min_by_key(|w| (**w as i32 - want as i32).abs()).unwrap_or(&400);
        if got != want && bold {
            self.lose(LossKind::Approximated, "weight", format!("bold is drawn as {got} in {}", fam.name));
        }
        (fam.name, got)
    }

    // ---- the brand library ----

    fn brand(&mut self, stem: &str) -> String {
        let deck = self.deck;
        let mut s = format!("// The theme of {stem}.pptx: its colours and fonts, and what its masters and layouts draw on every slide.\n\n");
        for (name, c) in &deck.scheme {
            let _ = writeln!(s, "let {name} = {}", c.hex());
        }
        let (font, _) = self.face(&self.base.font.clone(), false);
        let mut line = format!("\ndeck page {} {} font {} size {} color {} leading {}", self.w(deck.width), self.w(deck.height), quote(font), self.w(self.base.size), self.col(self.base.color), n(self.leading));
        if let Some(p) = deck.fill.as_ref().filter(|p| !matches!(p, Paint::Image { .. })) {
            let _ = write!(line, " fill {}", self.paint(p));
        }
        if let Some((_, a)) = deck.scheme.iter().find(|(k, _)| k == "accent1") {
            let _ = write!(line, " accent {}", self.col(*a));
        }
        s.push_str(&line);
        s.push('\n');
        self.out = s;
        for (i, shapes) in deck.masters.iter().enumerate() {
            let name = format!("master_{}", i + 1);
            if !shapes.is_empty() {
                self.decoration(&name, shapes);
            }
            self.master_names.push(if shapes.is_empty() { String::new() } else { name });
        }
        let mut used: Vec<String> = Vec::new();
        for l in &deck.layouts {
            if l.shapes.is_empty() {
                used.push(String::new());
                continue;
            }
            let base = format!("layout_{}", identifier(&l.name));
            let mut name = base.clone();
            let mut k = 1;
            while used.contains(&name) {
                k += 1;
                name = format!("{base}_{k}");
            }
            self.decoration(&name, &l.shapes);
            used.push(name);
        }
        self.layout_names = used;
        std::mem::take(&mut self.out)
    }

    fn decoration(&mut self, name: &str, shapes: &[Shape]) {
        self.out.push('\n');
        self.put(0, &format!("def {name}()"));
        self.put(1, &format!("stack at 0 0 w {} h {}", self.w(self.deck.width), self.w(self.deck.height)));
        for sh in shapes {
            self.shape(sh, 2, Pos::At);
        }
    }

    // ---- the deck ----

    fn slides(&mut self, stem: &str, brand: &str) {
        let deck = self.deck;
        let head = format!("use {}\n", quote(&format!("{stem}-brand.tela")));
        let mut out = head.clone();
        for (i, sl) in deck.slides.iter().enumerate() {
            self.slide = i + 1;
            out.push('\n');
            let text = self.arranged(sl, &head, brand);
            out.push_str(&text);
            self.slides.push(text);
        }
        self.out = out;
    }

    /// A slide in rows and columns, as far as the compiler confirms each shape lands where it was. Groups are taken
    /// apart, so their shapes join the flow; what lands elsewhere is left where it was, with `at`, and the flow tried
    /// again without it. A tidy slide is tried with the loosest tolerances first, and with tighter ones while it has
    /// more overlaps, texts that do not stand out, texts off the page or warnings than the exact copy of the slide.
    fn arranged(&mut self, sl: &Slide, head: &str, brand: &str) -> String {
        let mut shapes = Vec::new();
        ungroup(&sl.shapes, (0.0, 0.0), &mut shapes);
        (self.loose, self.whole, self.dropping) = (EXACT, false, false);
        let (placed, lines) = self.slide_text(sl, &shapes, None);
        let Some(seen) = self.host.boxes(brand, &format!("{head}{placed}")) else { return self.slide_text(sl, &sl.shapes, None).0 };
        let offset = head.lines().count();
        let mut boxes: Vec<Option<(f32, f32, f32, f32)>> = lines.iter().map(|l| seen.get(&(l + offset)).copied()).collect();
        // A tidy text in a box taller than it, anchored in the middle or at the bottom, is the text alone, where its
        // words are: no box around it to keep it there.
        if self.tidy {
            for k in 0..shapes.len() {
                let sh = &shapes[k];
                let framed = sh.text.as_ref().is_some_and(|t| t.anchor != Anchor::Top && Self::bare_text(sh) && Self::one_block(t));
                let (Some(b), Some(&(_, ty, _, th))) = (boxes[k], seen.get(&(lines[k] + 1 + offset))) else { continue };
                if framed {
                    (shapes[k].y, shapes[k].h) = (ty as f64, th as f64);
                    shapes[k].text.iter_mut().for_each(|t| t.anchor = Anchor::Top);
                    boxes[k] = Some((b.0, ty, b.2, th));
                }
            }
        }
        // The compiler's boxes are whole pixels; where an edge is the shape's own, its exact place is taken.
        let exact = |m: f32, own: f64| if (m as f64 - own).abs() <= 1.0 { own } else { m as f64 };
        let items: Vec<flow::Item> = shapes
            .iter()
            .zip(&boxes)
            .map(|(sh, b)| {
                let (x, y, w, h) = b.unwrap_or((0.0, 0.0, 0.0, 0.0));
                let (left, top) = (exact(x, sh.x), exact(y, sh.y));
                let (right, bottom) = (exact(x + w, sh.x + sh.w), exact(y + h, sh.y + sh.h));
                let bare = Self::bare_text(sh);
                flow::Item { rect: Rect { x: left, y: top, w: right - left, h: bottom - top }, holds: !Self::loose(sh) && !bare && !matches!(sh.geom, Geom::Line), text: Self::loose(sh) || bare }
            })
            .collect();
        let ladder: &[Looseness] = if self.tidy { &TIDY } else { &[EXACT] };
        // What the exact copy of the slide has wrong, for the tidy attempts to match.
        let base = match self.exact {
            Some(ex) => self.host.faults(&ex.brand, &format!("{head}{}", ex.slides[self.slide - 1])),
            None => None,
        };
        // The tolerances are for a slide 1920 pixels wide.
        let unit = self.deck.width / 1920.0;
        // Of the attempts that are no worse than the exact copy, the one that leaves fewest shapes with `at`, the
        // looser first.
        let mut best: Option<(usize, String)> = None;
        for lv in ladder {
            self.loose = if lv.land > NEAR { Looseness { land: lv.land * unit as f32, align: lv.align * unit, ..*lv } } else { *lv };
            let Some(text) = self.flowed(sl, head, brand, &shapes, &items, &boxes) else {
                if self.tidy {
                    continue;
                }
                return self.slide_text(sl, &sl.shapes, None).0;
            };
            if !self.tidy {
                return text;
            }
            let fine = matches!((&base, self.host.faults(brand, &format!("{head}{text}"))), (Some(b), Some(f)) if !f.worse_than(b));
            let kept = free_count(&text);
            if fine && best.as_ref().is_none_or(|(n, _)| kept < *n) {
                if kept == 0 {
                    return text;
                }
                best = Some((kept, text));
            }
        }
        // Where no attempt is as good, the exact copy of the slide stays.
        best.map_or_else(|| self.exact.map_or_else(String::new, |ex| ex.slides[self.slide - 1].clone()), |(_, text)| text)
    }

    /// The flow for the slide at the current looseness: the shapes in rows and columns, those that land more than
    /// `land` pixels from where they were taken out and written with `at`, until every one lands. Nothing when the
    /// slide has no flow or the compiler refuses what was written.
    fn flowed(&mut self, sl: &Slide, head: &str, brand: &str, shapes: &[Shape], items: &[flow::Item], boxes: &[Option<(f32, f32, f32, f32)>]) -> Option<String> {
        let offset = head.lines().count();
        let page = Rect { x: 0.0, y: 0.0, w: self.deck.width, h: self.deck.height };
        let mut free: Vec<bool> = boxes.iter().map(Option::is_none).collect();
        let mut pinned = vec![false; shapes.len()];
        // Gaps and margins in whole pixels, and the insets of centred texts left out, where that still puts every
        // shape where it was; else as they are.
        let steps: &[(bool, bool)] = if self.loose.drop_insets { &[(true, true), (true, false), (false, false)] } else { &[(true, false), (false, false)] };
        let mut step = 0;
        loop {
            let mut plan = flow::arrange(items, page, &free, &pinned, self.loose.align, self.loose.holding, self.tidy);
            plan.area.as_ref()?;
            let mut equal;
            let shapes = if self.tidy {
                let mut sizes: Vec<(f64, f64)> = shapes.iter().map(|s| (s.w, s.h)).collect();
                flow::equalize(&mut plan, items, &mut sizes, self.loose.align, self.deck.width / 1920.0);
                equal = shapes.to_vec();
                equal.iter_mut().zip(&sizes).for_each(|(s, (w, h))| (s.w, s.h) = (*w, *h));
                &equal[..]
            } else {
                shapes
            };
            (self.whole, self.dropping) = steps[step];
            let (text, at) = self.slide_text(sl, shapes, Some(&plan));
            let rooms = std::mem::take(&mut self.rooms);
            let got = self.host.boxes(brand, &format!("{head}{text}"))?;
            let land = self.loose.land;
            let off: Vec<usize> = (0..shapes.len())
                .filter(|&k| boxes[k].is_some() && !pinned[k])
                .filter(|&k| {
                    let want = boxes[k].unwrap_or_default();
                    let room = rooms[k].map(|v| v as f32);
                    got.get(&(at[k] + offset)).map(|b| (b.0 + room[0], b.1 + room[1], b.2 - room[0] - room[2], b.3 - room[1] - room[3])).as_ref().is_none_or(|b| {
                        let far = (b.0 - want.0).abs() > land || (b.1 - want.1).abs() > land;
                        far || (!Self::loose(&shapes[k]) && ((b.2 - want.2).abs() > land || (b.3 - want.3).abs() > land))
                    })
                })
                .collect();
            if off.is_empty() {
                return Some(text);
            }
            if step + 1 < steps.len() {
                step += 1;
                continue;
            }
            // A shape in the flow that lands elsewhere leaves it; one left where it was, inside a row or a column that
            // is not where it was reckoned, goes on the slide itself.
            for &k in &off {
                if plan.free.contains(&k) {
                    pinned[k] = true;
                } else {
                    free[k] = true;
                }
            }
            step = 0;
        }
    }

    /// A slide's text, with the line each shape starts on: every shape with `at`, or as `plan` arranges them.
    fn slide_text(&mut self, sl: &Slide, shapes: &[Shape], plan: Option<&Plan>) -> (String, Vec<usize>) {
        let deck = self.deck;
        let saved = std::mem::take(&mut self.out);
        self.lines = 0;
        self.put(0, &format!("// Slide {}", self.slide));
        let mut head = String::from("slide");
        if let Some(p) = sl.fill.as_ref().filter(|p| !matches!(p, Paint::Image { .. }) && deck.fill.as_ref() != Some(*p)) {
            let _ = write!(head, " fill {}", self.paint(p));
        }
        if let Some(area) = plan.and_then(|p| p.area.as_ref()) {
            head.push_str(&self.area_props(area));
        }
        self.put(0, &head);
        for note in &sl.notes {
            self.put(1, &format!("notes {}", quote(note)));
        }
        if let Some(Paint::Image { media, alpha, .. }) = &sl.fill {
            self.put(1, &format!("image {} at 0 0 w {} h {}{}", quote(media), n(deck.width), n(deck.height), if *alpha < 0.995 { format!(" opacity {}", n(*alpha)) } else { String::new() }));
        }
        let layout = sl.layout.map(|li| &deck.layouts[li]);
        if sl.master_shapes && layout.is_none_or(|l| l.shows_master) {
            let mi = layout.map_or(0, |l| l.master);
            if let Some(name) = self.master_names.get(mi).filter(|s| !s.is_empty()).cloned() {
                self.put(1, &name);
            }
        }
        if let Some(name) = sl.layout.and_then(|li| self.layout_names.get(li)).filter(|s| !s.is_empty()).cloned() {
            self.put(1, &name);
        }
        let mut lines = vec![0; shapes.len()];
        self.rooms = vec![[0.0; 4]; shapes.len()];
        match plan {
            None => {
                for (k, sh) in shapes.iter().enumerate() {
                    self.shape(sh, 1, Pos::At);
                    lines[k] = self.element_line;
                }
            }
            Some(p) => {
                if let Some(area) = &p.area {
                    self.line_kids(&area.line, 1, shapes, &mut lines);
                }
            }
        }
        (std::mem::replace(&mut self.out, saved), lines)
    }

    /// A text, a list or a table: its height is its content's, so only where it starts is compared.
    fn loose(sh: &Shape) -> bool {
        matches!(sh.geom, Geom::Table(_)) || Self::plain_text(sh)
    }

    /// A gap or a margin of the flow, in whole pixels when `whole` says so.
    fn num(&self, v: f64) -> String {
        n(if self.whole { v.round() } else { v })
    }

    /// The margins, gap and arrangement of a box that holds a flow: the slide, or the column on a holder.
    fn area_props(&self, area: &Area) -> String {
        let (py, px) = (self.num(area.pad.0), self.num(area.pad.1));
        let mut s = String::new();
        if py != "0" || px != "0" {
            let _ = if py == px { write!(s, " padding {py}") } else { write!(s, " padding {py} {px}") };
        }
        match area.main {
            Cross::Start => {}
            Cross::Center => s.push_str(" valign middle"),
            Cross::End => s.push_str(" valign bottom"),
        }
        s.push_str(&self.line_props(&area.line, [0.0; 4]));
        s
    }

    /// The padding that is room for a row, a column or a pair to keep its distance from an edge, as top, right, bottom and left.
    fn room_padding(&self, room: [f64; 4]) -> String {
        if room.iter().all(|v| *v < 0.5) { String::new() } else { format!(" padding {} {} {} {}", self.num(room[1]), self.num(room[2]), self.num(room[3]), self.num(room[0])) }
    }

    /// The gap and the arrangement across of a row or a column, and `room` it keeps from its parent's edge.
    fn line_props(&self, line: &Line, room: [f64; 4]) -> String {
        let mut s = String::new();
        match (line.cross, line.down) {
            (Cross::Start, _) => {}
            (Cross::Center, true) => s.push_str(" align center"),
            (Cross::End, true) => s.push_str(" align right"),
            (Cross::Center, false) => s.push_str(" valign middle"),
            (Cross::End, false) => s.push_str(" valign bottom"),
        }
        if let Some(size) = line.size {
            let grown = if line.down { room[0] + room[2] } else { room[1] + room[3] };
            let _ = write!(s, " {} {}", if line.down { "w" } else { "h" }, self.num(size + grown));
        }
        let gap = self.num(line.gap);
        match line.grid {
            Some(grid) => {
                let _ = write!(s, " w {} gap {} {}", self.num(grid.width + room[0] + room[2]), self.num(grid.gaps.0), self.num(grid.gaps.1));
            }
            None if gap != "0" => {
                let _ = write!(s, " gap {gap}");
            }
            None => {}
        }
        s.push_str(&self.room_padding(room));
        s
    }

    /// The children of a row or a column, with the shapes left where they were among them, from its corner.
    fn line_kids(&mut self, line: &Line, depth: usize, shapes: &[Shape], lines: &mut [usize]) {
        for at in 0..=line.kids.len() {
            for f in line.free.iter().filter(|f| f.before == at) {
                let sh = &shapes[f.item];
                self.shape(&Shape { x: sh.x - f.origin.0, y: sh.y - f.origin.1, ..sh.clone() }, depth, Pos::At);
                lines[f.item] = self.element_line;
            }
            if let Some(kid) = line.kids.get(at) {
                self.kid(kid, line.down, depth, shapes, lines);
            }
        }
    }

    /// A child of a row (`down` false) or a column, inside a wrapper that keeps its distance from the start edge.
    fn kid(&mut self, kid: &Kid, down: bool, depth: usize, shapes: &[Shape], lines: &mut [usize]) {
        let mut depth = depth;
        let place = match (kid.place, down) {
            (Cross::Start, _) => "",
            (Cross::Center, true) => " place center",
            (Cross::End, true) => " place right",
            (Cross::Center, false) => " place middle",
            (Cross::End, false) => " place bottom",
        };
        let own = self.tidy
            && kid.offset > 0.5
            && match &kid.node {
                Node::Item(i) => Self::plain_text(&shapes[*i]),
                Node::Line(_) | Node::Pair { .. } => true,
                Node::Holder(..) => false,
            };
        if own {
            // A text, a row or a column keeps its distance from the edge in its own padding, not in a box around it.
            let (side, far) = (kid.place == Cross::End, kid.offset);
            self.room = match (down, side) {
                (true, false) => [far, 0.0, 0.0, 0.0],
                (true, true) => [0.0, 0.0, far, 0.0],
                (false, false) => [0.0, far, 0.0, 0.0],
                (false, true) => [0.0, 0.0, 0.0, far],
            };
            self.tail = place.to_string();
        } else if kid.offset > 0.5 {
            self.put(depth, &if down { format!("column padding 0 {}{place}", self.num(kid.offset)) } else { format!("row padding {} 0{place}", self.num(kid.offset)) });
            depth += 1;
        } else {
            self.tail = place.to_string();
        }
        match &kid.node {
            Node::Item(i) => {
                let room = self.room;
                self.shape(&shapes[*i], depth, Pos::Flow);
                lines[*i] = self.element_line;
                self.rooms[*i] = room;
            }
            Node::Pair { first, second, down, size, cross } => {
                let across = match (cross, down) {
                    (Cross::Start, _) => "",
                    (Cross::Center, true) => " align center",
                    (Cross::End, true) => " align right",
                    (Cross::Center, false) => " valign middle",
                    (Cross::End, false) => " valign bottom",
                };
                let room = std::mem::take(&mut self.room);
                let grown = if *down { room[1] + room[3] } else { room[0] + room[2] };
                self.put(depth, &format!("stack {} {}{across}{}", if *down { "h" } else { "w" }, self.num(*size + grown), self.room_padding(room)));
                self.shape(&shapes[*first], depth + 1, Pos::Flow);
                lines[*first] = self.element_line;
                self.tail = if *down { " place bottom" } else { " place right" }.to_string();
                self.shape(&shapes[*second], depth + 1, Pos::Flow);
                lines[*second] = self.element_line;
            }
            Node::Holder(i, area) if self.tidy && Self::box_only(&shapes[*i]) => {
                // The box is the column that holds the others.
                let sh = &shapes[*i];
                if let Some(d) = &sh.descr {
                    self.put(depth, &format!("// {}", d.replace(['\n', '\r'], " ")));
                }
                let line = self.lines + 1;
                let head = format!("column w {} h {}{}{}{}", self.w(sh.w), self.w(sh.h), self.looks(sh), self.radius(&sh.geom, sh.w, sh.h), self.area_props(area));
                self.put(depth, &head);
                lines[*i] = line;
                self.line_kids(&area.line, depth + 1, shapes, lines);
            }
            Node::Holder(i, area) => {
                let sh = &shapes[*i];
                self.put(depth, &format!("stack w {} h {}", self.w(sh.w), self.w(sh.h)));
                self.shape(sh, depth + 1, Pos::Flow);
                lines[*i] = self.element_line;
                self.put(depth + 1, &format!("column{}", self.area_props(area)));
                self.line_kids(&area.line, depth + 2, shapes, lines);
            }
            Node::Line(line) => {
                let room = std::mem::take(&mut self.room);
                let name = match line.grid {
                    Some(grid) => format!("grid {}", grid.columns),
                    None if line.down => String::from("column"),
                    None => String::from("row"),
                };
                self.put(depth, &format!("{name}{}", self.line_props(line, room)));
                self.line_kids(line, depth + 1, shapes, lines);
            }
        }
    }

    // ---- shapes ----

    fn at(&self, sh: &Shape, pos: Pos) -> String {
        match pos {
            Pos::At => format!("at {} {} w {} h {}", self.w(sh.x), self.w(sh.y), self.w(sh.w), self.w(sh.h)),
            Pos::Flow => format!("w {} h {}", self.w(sh.w), self.w(sh.h)),
        }
    }

    /// A text box with nothing drawn around it, written as a bare `text` or `list`.
    fn plain_text(sh: &Shape) -> bool {
        sh.text.as_ref().is_some_and(|t| t.anchor == Anchor::Top) && Self::bare_text(sh)
    }

    /// Whether a text is written as one `text`: its paragraphs make a single block.
    fn one_block(t: &Text) -> bool {
        let mut paras = t.paras.clone();
        while paras.last().is_some_and(|p| p.runs.iter().all(|r| r.text.trim().is_empty())) && paras.len() > 1 {
            paras.pop();
        }
        matches!(&Self::blocks(&paras)[..], [Block::Text(_)])
    }

    /// A text with nothing drawn around it, anchored anywhere in its box: other texts may run into its box, but
    /// nothing sits on it.
    fn bare_text(sh: &Shape) -> bool {
        sh.text.is_some()
            && matches!(sh.geom, Geom::Rect)
            && sh.fill.is_none()
            && sh.stroke.is_none()
            && sh.shadow.is_none()
            && Self::rotation(sh).is_empty()
    }

    /// A plain box with nothing in it, which can be the column that holds others: a rectangle, a rounded box or a
    /// circle, with a fill, an outline or a shadow of its own.
    fn box_only(sh: &Shape) -> bool {
        let shape = match sh.geom {
            Geom::Rect | Geom::Round(_) => true,
            Geom::Ellipse => (sh.w - sh.h).abs() <= 1.0,
            _ => false,
        };
        shape && sh.text.is_none() && !matches!(sh.fill, Some(Paint::Image { .. })) && Self::rotation(sh).is_empty()
    }

    fn rotation(sh: &Shape) -> String {
        if sh.rotate.rem_euclid(360.0).abs() > 0.05 { format!(" rotate {}", n(sh.rotate.rem_euclid(360.0))) } else { String::new() }
    }

    /// Fill, outline and shadow.
    fn looks(&self, sh: &Shape) -> String {
        let mut s = String::new();
        if let Some(p) = sh.fill.as_ref().filter(|p| !matches!(p, Paint::Image { .. })) {
            let _ = write!(s, " fill {}", self.paint(p));
        }
        if let Some(st) = &sh.stroke {
            let _ = write!(s, " stroke {} {}", self.paint(&st.paint), self.w(st.width));
            if let Some((d, g)) = st.dash {
                let _ = write!(s, " dash {} {}", self.w(d), self.w(g));
            }
        }
        if let Some(sd) = &sh.shadow {
            let _ = write!(s, " shadow {} {} {}", self.w(sd.blur), self.w(sd.offset), self.col(sd.color));
        }
        s
    }

    fn radius(&self, geom: &Geom, w: f64, h: f64) -> String {
        match geom {
            Geom::Round(r) if r.iter().all(|v| (v - r[0]).abs() < 0.05) => format!(" radius {}", self.w(r[0])),
            Geom::Round(r) => format!(" radius {} {} {} {}", self.w(r[0]), self.w(r[1]), self.w(r[2]), self.w(r[3])),
            Geom::Ellipse => format!(" radius {}", self.w(w.min(h) / 2.0)),
            _ => String::new(),
        }
    }

    /// The shape; `element_line` is left on its first line, or 0 when it draws nothing.
    fn shape(&mut self, sh: &Shape, depth: usize, pos: Pos) {
        if let Some(d) = &sh.descr {
            self.put(depth, &format!("// {}", d.replace(['\n', '\r'], " ")));
        }
        let line = self.lines + 1;
        match &sh.geom {
            Geom::Group(kids) if self.tidy && !self.picturing && sketch(kids) && self.group_picture(sh, depth, pos) => {}
            Geom::Group(kids) => {
                self.put(depth, &format!("stack {}{}", self.at(sh, pos), Self::rotation(sh)));
                let mut run: Vec<(&Shape, Vec<Path>)> = Vec::new();
                for k in kids {
                    match framed(k, sh.w, sh.h) {
                        Some(paths) if self.tidy && !self.picturing => run.push((k, paths)),
                        Some(paths) => self.framed(k, &paths, depth + 1),
                        None => {
                            self.framed_picture(sh, &mut run, depth + 1);
                            self.shape(k, depth + 1, Pos::At);
                        }
                    }
                }
                self.framed_picture(sh, &mut run, depth + 1);
            }
            Geom::Table(t) => self.table(sh, t, depth, pos),
            Geom::Picture(p) => self.picture(sh, p, depth, pos),
            Geom::Frame(label) => self.frame(sh, label, depth, pos),
            _ => self.outline(sh, depth, pos),
        }
        self.element_line = if self.lines >= line { line } else { 0 };
    }

    /// Outlines of a drawing's shape in the drawing's own box, so they need no position of their own.
    fn framed(&mut self, sh: &Shape, paths: &[Path], depth: usize) {
        if let Some(d) = &sh.descr {
            self.put(depth, &format!("// {}", d.replace(['\n', '\r'], " ")));
        }
        let looks = self.looks(sh);
        for p in paths {
            let pts = outline(p, sh.fill.is_some()).iter().map(|(x, y)| format!("[{},{}]", n4(*x), n4(*y))).collect::<Vec<_>>().join(",");
            let closed = if p.closed && sh.fill.is_some() { " closed" } else { "" };
            self.put(depth, &format!("poly [{pts}]{closed}{looks}"));
        }
    }

    /// A group kept whole as a drawing, written as a picture of it; false when the picture cannot be made.
    fn group_picture(&mut self, sh: &Shape, depth: usize, pos: Pos) -> bool {
        let margin = bleed(std::slice::from_ref(sh));
        let alone = Shape { x: margin, y: margin, rotate: 0.0, descr: None, ..sh.clone() };
        let (place, turn) = (self.at(sh, pos), Self::rotation(sh));
        self.drawing((sh.w, sh.h), margin, &place, &turn, depth, |e| e.shape(&alone, 1, Pos::At))
    }

    /// The free-form outlines and rules gathered from a group that also holds texts or pictures, written as one
    /// picture the size of the group; they are written as they are when it cannot be made. Empties `run`.
    fn framed_picture(&mut self, group: &Shape, run: &mut Vec<(&Shape, Vec<Path>)>, depth: usize) {
        if run.is_empty() {
            return;
        }
        let margin = bleed(&run.iter().map(|(k, _)| (*k).clone()).collect::<Vec<_>>());
        let (w, h) = (group.w, group.h);
        let place = format!("at 0 0 w {} h {}", self.w(w), self.w(h));
        let drawn = self.drawing((w, h), margin, &place, "", depth, |e| {
            e.put(1, &format!("stack at {} {} w {} h {}", e.w(margin), e.w(margin), e.w(w), e.w(h)));
            for (k, paths) in run.iter() {
                e.framed(k, paths, 2);
            }
        });
        if !drawn {
            for (k, paths) in run.iter() {
                self.framed(k, paths, depth);
            }
        }
        run.clear();
    }

    /// A drawing of `size` as a picture on a transparent page: `body` writes it, from `margin` pixels in, at depth 1.
    /// The same drawing is one file wherever it is. It is put at `place`, turned by `turn`. False when it cannot be
    /// drawn.
    fn drawing(&mut self, size: (f64, f64), margin: f64, place: &str, turn: &str, depth: usize, body: impl FnOnce(&mut Self)) -> bool {
        if size.0 < 1.0 || size.1 < 1.0 {
            return false;
        }
        let saved = (std::mem::take(&mut self.out), self.lines, std::mem::take(&mut self.tail), self.element_line);
        self.picturing = true;
        body(self);
        self.picturing = false;
        let lines = std::mem::replace(&mut self.out, saved.0);
        (self.lines, self.tail, self.element_line) = (saved.1, saved.2, saved.3);
        let (pw, ph) = (size.0 + 2.0 * margin, size.1 + 2.0 * margin);
        let key = format!("{pw} {ph}\n{lines}");
        let name = match self.drawn.get(&key) {
            Some(name) => name.clone(),
            None => {
                let prefix = format!("media/drawing-{}-", if self.slide == 0 { String::from("brand") } else { self.slide.to_string() });
                let name = format!("{prefix}{}.png", self.drawn.values().filter(|v| v.starts_with(&prefix)).count() + 1);
                let Some(png) = self.host.draw(&name, &format!("deck page {} {}\nslide\n{lines}", n(pw), n(ph)), pw, ph) else { return false };
                self.media.push((name.clone(), png));
                self.drawn.insert(key, name.clone());
                name
            }
        };
        if margin > 0.0 {
            self.put(depth, &format!("stack {place}{turn}"));
            self.put(depth + 1, &format!("image {} at {} {} w {} h {}", quote(&name), self.w(-margin), self.w(-margin), self.w(pw), self.w(ph)));
        } else {
            self.put(depth, &format!("image {} {place}{turn}", quote(&name)));
        }
        true
    }

    fn frame(&mut self, sh: &Shape, label: &str, depth: usize, pos: Pos) {
        self.put(depth, &format!("stack {} stroke #8A8F98 2 dash 10 8 fill #8A8F9822{}", self.at(sh, pos), Self::rotation(sh)));
        self.put(depth + 1, &format!("text {} color #8A8F98 size 28 align center place middle", quote(label)));
    }

    /// A rectangle, ellipse, rounded box, free-form outline or arc, with the text inside it.
    fn outline(&mut self, sh: &Shape, depth: usize, pos: Pos) {
        let rectlike = matches!(sh.geom, Geom::Rect | Geom::Round(_) | Geom::Ellipse);
        let image = match &sh.fill {
            Some(Paint::Image { media, alpha, rect }) => Some((media.clone(), *alpha, *rect)),
            _ => None,
        };
        let radius = self.radius(&sh.geom, sh.w, sh.h);
        if let Some(text) = sh.text.as_ref().filter(|_| image.is_none() && Self::plain_text(sh)) {
            let at = if pos == Pos::At { format!("at {} {}", self.w(sh.x), self.w(sh.y)) } else { String::new() };
            let at = if text.wrap || text.paras.iter().any(|p| p.align != Align::Left) { format!("{at} w {}", self.w(sh.w + self.room[0] + self.room[2])) } else { at };
            self.text_content(text, at.trim(), "", false, depth);
            return;
        }
        if sh.text.is_none() && image.is_none() {
            self.geometry(sh, pos, &Self::rotation(sh), depth);
            return;
        }
        let valign = match sh.text.as_ref().map(|t| t.anchor) {
            Some(Anchor::Middle) => " valign middle",
            Some(Anchor::Bottom) => " valign bottom",
            _ => "",
        };
        // A picture that does not fill the box, or reaches past it, is placed in it and cut by it.
        let placed = image.as_ref().filter(|(.., r)| r[0].abs() > 0.005 || r[1].abs() > 0.005 || (r[2] - 1.0).abs() > 0.005 || (r[3] - 1.0).abs() > 0.005).map(|(.., r)| *r);
        if rectlike {
            let clip = if image.is_some() { " clip" } else { "" };
            self.put(depth, &format!("stack {}{}{}{}{}{}", self.at(sh, pos), self.looks(sh), radius, clip, valign, Self::rotation(sh)));
        } else {
            let clip = if placed.is_some() { " clip" } else { "" };
            self.put(depth, &format!("stack {}{clip}{}{}", self.at(sh, pos), valign, Self::rotation(sh)));
            if image.is_some() {
                self.lose(LossKind::Approximated, "picture fill", "a picture inside a free-form shape is drawn without being cut to its outline");
            }
            self.geometry(sh, Pos::Flow, "", depth + 1);
        }
        if let Some((media, alpha, _)) = image {
            let opacity = if alpha < 0.995 { format!(" opacity {}", n(alpha)) } else { String::new() };
            let at = placed.map_or(String::new(), |[x, y, w, h]| format!(" at {} {} w {} h {}", self.w(x * sh.w), self.w(y * sh.h), self.w(w * sh.w), self.w(h * sh.h)));
            self.put(depth + 1, &format!("image {}{at}{opacity}", quote(&media)));
        }
        if let Some(text) = &sh.text {
            let place = if text.wrap {
                String::new()
            } else {
                match text.paras.first().map_or(Align::Left, |p| p.align) {
                    Align::Left => " place left".to_string(),
                    Align::Center => " place center".to_string(),
                    Align::Right => " place right".to_string(),
                }
            };
            self.text_content(text, "", &place, true, depth + 1);
        }
    }

    /// The shape itself, without its text, turned by `turn`.
    fn geometry(&mut self, sh: &Shape, pos: Pos, turn: &str, depth: usize) {
        let looks = self.looks(sh);
        let at = self.at(sh, pos);
        match &sh.geom {
            Geom::Rect | Geom::Round(_) | Geom::Ellipse => {
                let kind = if matches!(sh.geom, Geom::Ellipse) { "ellipse" } else { "rect" };
                let radius = if matches!(sh.geom, Geom::Ellipse) { String::new() } else { self.radius(&sh.geom, sh.w, sh.h) };
                self.put(depth, &format!("{kind} {at}{looks}{radius}{turn}"));
            }
            Geom::Line => {
                let stroke = sh.stroke.as_ref();
                let width = stroke.map_or(2.0, |s| s.width);
                let style = self.looks(sh);
                let spot = |x: f64, y: f64| if pos == Pos::At { format!(" at {} {}", self.w(x), self.w(y)) } else { String::new() };
                if sh.h.abs() < 0.5 {
                    self.put(depth, &format!("line{} w {} h {}{style}{turn}", spot(sh.x, sh.y - width / 2.0), self.w(sh.w), self.w(width)));
                } else if sh.w.abs() < 0.5 {
                    self.put(depth, &format!("line{} w {} h {}{style}{turn}", spot(sh.x - width / 2.0, sh.y), self.w(width), self.w(sh.h)));
                } else {
                    let (a, b) = (if sh.flip_h { (1.0, 0.0) } else { (0.0, 1.0) }, if sh.flip_v { (1.0, 0.0) } else { (0.0, 1.0) });
                    self.put(depth, &format!("poly [[{},{}],[{},{}]] {at}{style}{turn}", self.w(a.0), self.w(b.0), self.w(a.1), self.w(b.1)));
                }
            }
            Geom::Poly(paths) => {
                if sh.fill.is_none() && sh.stroke.is_none() {
                    return;
                }
                if self.tidy && !self.picturing {
                    let margin = bleed(std::slice::from_ref(sh));
                    let alone = Shape { x: margin, y: margin, rotate: 0.0, descr: None, text: None, ..sh.clone() };
                    let place = self.at(sh, pos);
                    if self.drawing((sh.w, sh.h), margin, &place, turn, depth, |e| e.shape(&alone, 1, Pos::At)) {
                        return;
                    }
                }
                // In the flow, the outlines of one shape go together in a stack, turned as one, or they would follow
                // one another.
                let (depth, at, turn) = if pos == Pos::Flow && paths.len() > 1 {
                    self.put(depth, &format!("stack {at}{turn}"));
                    (depth + 1, String::new(), "")
                } else {
                    (depth, format!(" {at}"), turn)
                };
                for p in paths {
                    let pts = outline(p, sh.fill.is_some()).iter().map(|(x, y)| format!("[{},{}]", n3(if sh.flip_h { 1.0 - x } else { *x }), n3(if sh.flip_v { 1.0 - y } else { *y }))).collect::<Vec<_>>().join(",");
                    let closed = if p.closed && sh.fill.is_some() { " closed" } else { "" };
                    self.put(depth, &format!("poly [{pts}]{at}{closed}{looks}{turn}"));
                }
            }
            Geom::Arc { from, to, thick } => {
                let thick = thick.map_or(String::new(), |t| format!(" thick {}", self.w(t)));
                self.put(depth, &format!("arc {at} from {} to {}{thick}{looks}{turn}", self.w(*from), self.w(*to)));
            }
            Geom::Picture(_) | Geom::Table(_) | Geom::Group(_) | Geom::Frame(_) => {}
        }
    }

    // ---- pictures ----

    fn picture(&mut self, sh: &Shape, p: &Picture, depth: usize, pos: Pos) {
        let size = self.deck.media.iter().find(|(name, _)| *name == p.media).and_then(|(_, bytes)| imagesize::blob_size(bytes).ok()).map(|s| (s.width as f64, s.height as f64));
        let [l, t, r, b] = p.crop;
        let (kept_w, kept_h) = (1.0 - l - r, 1.0 - t - b);
        let uncropped = p.crop.iter().all(|c| c.abs() < 0.005);
        // `image` fits the picture to its box by cutting the sides, which is what the crop says only when it cuts the
        // same from both sides of one axis and the kept part has the box's proportions; any other crop is placed.
        let fits = size.is_some_and(|(iw, ih)| {
            let shown = (iw * kept_w) / (ih * kept_h).max(1.0);
            (shown / (sh.w / sh.h.max(1.0)) - 1.0).abs() <= 0.03
        });
        let symmetric = uncropped || (fits && (l - r).abs() < 0.01 && (t - b).abs() < 0.01 && (l + r < 0.01 || t + b < 0.01));
        if uncropped && size.is_some() && !fits {
            self.lose(LossKind::Approximated, "picture proportions", "a stretched picture is drawn cropped to its frame");
        }
        let opacity = if p.alpha < 0.995 { format!(" opacity {}", n(p.alpha)) } else { String::new() };
        let radius = if p.radius > 0.05 { format!(" radius {}", self.w(p.radius)) } else { String::new() };
        let looks = self.looks(sh);
        if symmetric {
            self.put(depth, &format!("image {} {}{radius}{opacity}{looks}{}", quote(&p.media), self.at(sh, pos), Self::rotation(sh)));
            return;
        }
        self.put(depth, &format!("stack {} clip{radius}{looks}{}", self.at(sh, pos), Self::rotation(sh)));
        let (full_w, full_h) = (sh.w / kept_w.max(0.01), sh.h / kept_h.max(0.01));
        self.put(depth + 1, &format!("image {} at {} {} w {} h {}{opacity}", quote(&p.media), self.w(-l * full_w), self.w(-t * full_h), self.w(full_w), self.w(full_h)));
    }

    // ---- text ----

    fn tela_font(&mut self, s: &RunStyle) -> (&'static str, u16) {
        self.face(&s.font, s.bold)
    }

    /// The properties that make `s` different from `base`.
    fn style_props(&mut self, s: &RunStyle, base: &RunStyle) -> String {
        let mut out = String::new();
        let ((fam, weight), (base_fam, base_weight)) = (self.tela_font(s), self.tela_font(base));
        if fam != base_fam {
            let _ = write!(out, " font {}", quote(fam));
        }
        if (s.size - base.size).abs() > 0.05 {
            let _ = write!(out, " size {}", self.w(s.size));
        }
        if weight != base_weight {
            let _ = write!(out, " weight {weight}");
        }
        if s.italic && !base.italic {
            out.push_str(" italic");
        }
        if s.color != base.color {
            let _ = write!(out, " color {}", self.col(s.color));
        }
        if s.underline != base.underline {
            out.push_str(if s.underline { " underline" } else { " underline none" });
        }
        if s.strike != base.strike {
            out.push_str(if s.strike { " strike" } else { " strike none" });
        }
        if s.upper && !base.upper {
            out.push_str(" upper");
        }
        if (s.tracking - base.tracking).abs() > 0.0005 {
            let _ = write!(out, " tracking {}", n3(s.tracking));
        }
        out
    }

    fn padding(&mut self, inset: [f64; 4]) -> String {
        let [l, t, r, b] = inset;
        if self.tidy && ((l - r).abs() > 0.5 || (t - b).abs() > 0.5) {
            return format!(" padding {} {} {} {}", self.w(t), self.w(r), self.w(b), self.w(l));
        }
        let (px, py) = if (l - r).abs() > 0.5 || (t - b).abs() > 0.5 {
            self.lose(LossKind::Approximated, "text insets", "uneven insets were averaged");
            ((l + r) / 2.0, (t + b) / 2.0)
        } else {
            (l, t)
        };
        if px.abs() < 0.05 && py.abs() < 0.05 { String::new() } else { format!(" padding {} {}", self.w(py), self.w(px)) }
    }

    fn blocks<'p>(paras: &'p [Para]) -> Vec<Block<'p>> {
        let mut blocks: Vec<Block<'p>> = Vec::new();
        let key = |p: &Para| match &p.bullet {
            Bullet::Char(c) => format!("c{c}{:?}", p.bullet_color),
            Bullet::Number(_) => format!("n{:?}", p.bullet_color),
            Bullet::None => String::new(),
        };
        for p in paras {
            let listed = p.bullet != Bullet::None;
            match blocks.last_mut() {
                Some(Block::List(items)) if listed && (p.level > items[0].level || key(p) == key(items[0])) => items.push(p),
                Some(Block::Text(group)) if !listed && {
                    let last = group[group.len() - 1];
                    last.align == p.align && (last.leading - p.leading).abs() < 0.02 && last.after + p.before < 1.0
                } => group.push(p),
                _ if listed => blocks.push(Block::List(vec![p])),
                _ => blocks.push(Block::Text(vec![p])),
            }
        }
        blocks
    }

    /// A text box's paragraphs: a `text`, a `list`, or a `column` of them. `at` and `extra` go on the first line.
    fn text_content(&mut self, text: &Text, at: &str, extra: &str, inside: bool, depth: usize) {
        let mut paras = text.paras.clone();
        while paras.last().is_some_and(|p| p.runs.iter().all(|r| r.text.trim().is_empty())) && paras.len() > 1 {
            paras.pop();
        }
        let blocks = Self::blocks(&paras);
        let [l, t, r, b] = text.inset;
        let default = (l - r).abs() < 1.0 && (t - b).abs() < 1.0 && (l - 14.0).abs() <= 1.5 && (t - 7.0).abs() <= 1.5;
        let centred = text.anchor == Anchor::Middle && text.paras.iter().all(|p| p.align == Align::Center);
        let mut inset = if inside && self.dropping && default && centred { [0.0; 4] } else { text.inset };
        let room = std::mem::take(&mut self.room);
        inset.iter_mut().zip(room).for_each(|(v, extra)| *v += extra);
        if let [Block::List(items)] = &blocks[..] {
            inset[0] += items[0].marker_x;
            inset[2] += items[0].marker_x;
        }
        let pad = self.padding(inset);
        let at = if at.is_empty() { String::new() } else { format!(" {at}") };
        if blocks.len() == 1 {
            let head = format!("{at}{pad}{extra}");
            self.block(&blocks[0], &head, 0.0, depth);
            return;
        }
        let mut gaps = Vec::new();
        for pair in blocks.windows(2) {
            let (a, b) = (match &pair[0] { Block::Text(v) | Block::List(v) => v[v.len() - 1] }, match &pair[1] { Block::Text(v) | Block::List(v) => v[0] });
            gaps.push(a.after + b.before);
        }
        let gap = gaps.iter().sum::<f64>() / gaps.len().max(1) as f64;
        if gaps.iter().any(|g| (g - gap).abs() > 3.0) {
            self.lose(LossKind::Approximated, "paragraph spacing", "uneven spacing between paragraphs was averaged");
        }
        let gap = if gap > 0.5 { format!(" gap {}", self.w(gap)) } else { String::new() };
        self.put(depth, &format!("column{at}{pad}{gap}{extra}"));
        for b in &blocks {
            let indent = if let Block::List(items) = b { items[0].marker_x } else { 0.0 };
            self.block(b, "", indent, depth + 1);
        }
    }

    /// `indent` is how far a list's markers sit from its left edge, when its first line does not already say.
    fn block(&mut self, b: &Block, head: &str, indent: f64, depth: usize) {
        match b {
            Block::Text(paras) => {
                let base = self.base.clone();
                self.text_element(depth, head, paras, &base);
            }
            Block::List(paras) => {
                let level = paras.iter().map(|p| p.level).min().unwrap_or(0);
                self.list(paras, &mut 0, level, head, indent, depth);
            }
        }
    }

    fn marker_width(p: &Para) -> f64 {
        match &p.bullet {
            Bullet::Number(_) => p.size * 1.1,
            Bullet::Char(c) => p.size * 0.5 * c.chars().count() as f64,
            Bullet::None => 0.0,
        }
    }

    /// A list and the lists nested in it; `head` is what goes on its first line besides the marker, `indent` how far
    /// its markers sit from its left edge.
    fn list(&mut self, paras: &[&Para], i: &mut usize, level: usize, head: &str, indent: f64, depth: usize) {
        let range: Vec<&Para> = paras[*i..].iter().copied().take_while(|p| p.level >= level).collect();
        let mine: Vec<&Para> = range.iter().copied().filter(|p| p.level == level).collect();
        let first = mine.first().copied().unwrap_or(paras[*i]);
        // Between the list's items, and between an item and the list nested after it.
        let gaps: Vec<f64> = range.windows(2).filter(|w| w[1].level == level || w[0].level == level).map(|w| w[0].after + w[1].before).collect();
        let row = gaps.iter().sum::<f64>() / gaps.len().max(1) as f64;
        let col = (first.text_x - first.marker_x - Self::marker_width(first)).max(4.0);
        let marker = match &first.bullet {
            Bullet::Number(unusual) => {
                if *unusual {
                    self.lose(LossKind::Approximated, "numbering", "lettered, roman and renumbered lists are numbered 1. 2. 3.");
                }
                String::from("number")
            }
            Bullet::Char(c) => quote(c),
            Bullet::None => String::from("none"),
        };
        let text_color = first.runs.first().map_or(self.base.color, |r| r.style.color);
        let marker_color = first.bullet_color.filter(|c| *c != text_color).map_or(String::new(), |c| format!(" {}", self.col(c)));
        let common = self.common_style(&mine);
        let base = self.base.clone();
        let shared = self.style_props(&common, &base);
        let pad = if indent > 0.5 && !head.contains("padding") { format!(" padding 0 {}", self.w(indent)) } else { String::new() };
        self.put(depth, &format!("list{head}{pad} gap {} {}{shared} marker {marker}{marker_color}", self.w(row), self.w(col)));
        while *i < paras.len() {
            let p = paras[*i];
            if p.level < level {
                break;
            }
            if p.level > level {
                let nested_indent = p.marker_x - first.text_x;
                self.list(paras, i, p.level, "", nested_indent, depth + 1);
                continue;
            }
            self.text_element(depth + 1, "", &[p], &common);
            *i += 1;
        }
    }

    /// What every item shares, so it is written once on the list; where they differ, the deck's own.
    fn common_style(&self, items: &[&Para]) -> RunStyle {
        let styles: Vec<&RunStyle> = items.iter().filter_map(|p| p.runs.first().map(|r| &r.style)).collect();
        let Some(first) = styles.first() else { return self.base.clone() };
        let mut c = self.base.clone();
        macro_rules! share {
            ($($f:ident),*) => { $(if styles.iter().all(|s| s.$f == first.$f) { c.$f = first.$f.clone(); })* };
        }
        share!(size, bold, color, font, underline, strike, tracking);
        c.italic = styles.iter().all(|s| s.italic);
        c.upper = styles.iter().all(|s| s.upper);
        c
    }

    /// One `text` for the paragraphs, with a `span` wherever the style changes.
    fn text_element(&mut self, depth: usize, head: &str, paras: &[&Para], inherited: &RunStyle) {
        let mut pieces: Vec<(String, RunStyle)> = Vec::new();
        for (k, p) in paras.iter().enumerate() {
            if k > 0 {
                match pieces.last_mut() {
                    Some(last) => last.0.push('\n'),
                    None => pieces.push((String::from("\n"), inherited.clone())),
                }
            }
            for run in &p.runs {
                match pieces.last_mut() {
                    Some(last) if last.1 == run.style || run.text == "\n" => last.0.push_str(&run.text),
                    _ => pieces.push((run.text.clone(), run.style.clone())),
                }
            }
        }
        while pieces.last().is_some_and(|p| p.0.ends_with('\n') && p.0.trim().is_empty() && pieces.len() > 1) {
            pieces.pop();
        }
        if pieces.is_empty() {
            pieces.push((String::new(), inherited.clone()));
        }
        let mut base = pieces[0].1.clone();
        base.italic = pieces.iter().all(|p| p.1.italic);
        base.upper = pieces.iter().all(|p| p.1.upper);
        let first_fits = pieces[0].1 == base;
        let p0 = paras[0];
        let mut line = format!("text {}{head}", if first_fits { quote(&pieces[0].0) } else { quote("") });
        let own = self.style_props(&base, inherited);
        line.push_str(&own);
        if (p0.leading - self.leading).abs() > 0.01 {
            let _ = write!(line, " leading {}", n(p0.leading));
        }
        match p0.align {
            Align::Left => {}
            Align::Center => line.push_str(" align center"),
            Align::Right => line.push_str(" align right"),
        }
        self.put(depth, &line);
        let rest = if first_fits { &pieces[1..] } else { &pieces[..] };
        for (text, style) in rest {
            if text.is_empty() {
                continue;
            }
            let props = self.style_props(style, &base);
            self.put(depth + 1, &format!("span {}{props}", quote(text)));
        }
    }

    // ---- tables ----

    fn table(&mut self, sh: &Shape, t: &Table, depth: usize, pos: Pos) {
        let weights = t.columns.iter().map(|c| self.w(*c)).collect::<Vec<_>>().join(", ");
        let width: f64 = t.columns.iter().sum();
        let at = if pos == Pos::At { format!(" at {} {}", self.w(sh.x), self.w(sh.y)) } else { String::new() };
        self.put(depth, &format!("table [{weights}]{at} w {}{}", self.w(width), Self::rotation(sh)));
        let mut uneven_borders = false;
        for (h, cells) in &t.rows {
            let row_fill = cells.first().and_then(|c| c.fill.clone()).filter(|f| cells.iter().all(|c| c.fill.as_ref() == Some(f)));
            let anchor = cells.first().map(|c| c.anchor).filter(|a| cells.iter().all(|c| c.anchor == *a));
            let mut row = String::from("row");
            if *h > 0.5 {
                let _ = write!(row, " h {}", self.w(*h));
            }
            if let Some(f) = &row_fill {
                let _ = write!(row, " fill {}", self.paint(f));
            }
            match anchor {
                Some(Anchor::Middle) => row.push_str(" valign middle"),
                Some(Anchor::Bottom) => row.push_str(" valign bottom"),
                _ => {}
            }
            self.put(depth + 1, &row);
            for c in cells {
                let mut extra = String::new();
                if let (None, Some(f)) = (&row_fill, &c.fill) {
                    let _ = write!(extra, " fill {}", self.paint(f));
                }
                if anchor.is_none() {
                    match c.anchor {
                        Anchor::Middle => extra.push_str(" place middle"),
                        Anchor::Bottom => extra.push_str(" place bottom"),
                        Anchor::Top => {}
                    }
                }
                match &c.text {
                    Some(text) if c.span.0 != 0 => self.text_content(text, "", &extra, false, depth + 2),
                    _ => self.put(depth + 2, &format!("text \"\"{extra}")),
                }
            }
            let borders: Vec<&Stroke> = cells.iter().filter_map(|c| c.bottom.as_ref()).collect();
            if let Some(b) = borders.first() {
                if borders.len() == cells.len() && borders.iter().all(|o| *o == *b) {
                    self.put(depth + 1, &format!("line stroke {} {}", self.paint(&b.paint), self.w(b.width)));
                } else {
                    uneven_borders = true;
                }
            }
        }
        if uneven_borders {
            self.lose(LossKind::Dropped, "cell borders", "borders that are not the same across a row are not drawn");
        }
    }
}

/// How many lines of a slide's text place something with `at`, not counting what is inside quotes.
fn free_count(text: &str) -> usize {
    text.lines().filter(|l| l.split('"').step_by(2).any(|outside| outside.contains(" at "))).count()
}

/// The points of a path; a closed one with nothing to fill goes back to its first point, since `closed` also fills.
fn outline(p: &Path, filled: bool) -> Vec<(f64, f64)> {
    let mut pts = p.points.clone();
    if p.closed && !filled && pts.first() != pts.last() {
        pts.extend(pts.first().copied());
    }
    pts
}

/// A point of a drawing as a share of its box, fine enough for a box as large as a slide.
fn n4(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { String::from("0") } else { s.to_string() }
}

fn n3(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { String::from("0") } else { s.to_string() }
}

/// Whether a group is a drawing to keep as a picture: nothing in it is a text, a picture or a table, and its shapes
/// cross one another or include a free-form outline, an arc or a slanted line.
fn sketch(kids: &[Shape]) -> bool {
    fn plain(kids: &[Shape]) -> bool {
        kids.iter().all(|k| match &k.geom {
            Geom::Group(inner) => plain(inner),
            Geom::Picture(_) | Geom::Table(_) | Geom::Frame(_) => false,
            _ => k.text.is_none() && !matches!(k.fill, Some(Paint::Image { .. })),
        })
    }
    fn freeform(kids: &[Shape]) -> bool {
        kids.iter().any(|k| match &k.geom {
            Geom::Group(inner) => freeform(inner),
            Geom::Poly(_) | Geom::Arc { .. } => true,
            Geom::Line => k.w.abs() >= 0.5 && k.h.abs() >= 0.5,
            _ => false,
        })
    }
    plain(kids) && (drawing(kids) || freeform(kids))
}

/// How far a stroke reaches past the box of the shapes it is drawn in, in whole pixels: the page of a picture of them
/// is that much larger on every side. Thin lines lose a hair and are not worth it.
fn bleed(shapes: &[Shape]) -> f64 {
    fn widest(shapes: &[Shape]) -> f64 {
        shapes.iter().map(|s| s.stroke.as_ref().map_or(0.0, |st| st.width).max(if let Geom::Group(kids) = &s.geom { widest(kids) } else { 0.0 })).fold(0.0, f64::max)
    }
    let w = widest(shapes);
    if w >= 3.0 { (w / 2.0).ceil() + 1.0 } else { 0.0 }
}

/// The shapes of groups that are not turned or flipped, as shapes of the slide, from the slide's corner.
/// A group whose shapes cross one another, rather than sitting side by side or one on another, is a drawing, as an
/// icon is, and is kept whole.
fn ungroup(shapes: &[Shape], (dx, dy): (f64, f64), out: &mut Vec<Shape>) {
    for sh in shapes {
        match &sh.geom {
            Geom::Group(kids) if sh.rotate.rem_euclid(360.0).abs() <= 0.05 && !sh.flip_h && !sh.flip_v && !drawing(kids) => ungroup(kids, (dx + sh.x, dy + sh.y), out),
            _ => out.push(Shape { x: sh.x + dx, y: sh.y + dy, ..sh.clone() }),
        }
    }
}

fn drawing(kids: &[Shape]) -> bool {
    let inside = |a: &Shape, b: &Shape| {
        let (ox, oy) = (a.x.max(b.x) - (a.x + a.w).min(b.x + b.w), a.y.max(b.y) - (a.y + a.h).min(b.y + b.h));
        ox.min(0.0) * oy.min(0.0) >= 0.98 * a.w * a.h
    };
    kids.iter().enumerate().any(|(i, a)| {
        kids[i + 1..].iter().any(|b| {
            let (ox, oy) = ((a.x + a.w).min(b.x + b.w) - a.x.max(b.x), (a.y + a.h).min(b.y + b.h) - a.y.max(b.y));
            ox > 0.5 && oy > 0.5 && !inside(a, b) && !inside(b, a)
        })
    })
}

/// The outlines of a free-form shape or a rule inside a group, turned as the shape is, in the group's box of `w` by
/// `h`; nothing for other shapes, or for one with text.
fn framed(sh: &Shape, w: f64, h: f64) -> Option<Vec<Path>> {
    if sh.text.is_some() || matches!(sh.fill, Some(Paint::Image { .. })) || w < 0.5 || h < 0.5 {
        return None;
    }
    let paths = match &sh.geom {
        Geom::Poly(paths) => paths.clone(),
        Geom::Line => vec![Path { points: vec![(0.0, 0.0), (1.0, 1.0)], closed: false }],
        _ => return None,
    };
    let (cx, cy) = (sh.x + sh.w / 2.0, sh.y + sh.h / 2.0);
    let (sin, cos) = sh.rotate.to_radians().sin_cos();
    let place = |(px, py): (f64, f64)| {
        let (px, py) = (if sh.flip_h { 1.0 - px } else { px }, if sh.flip_v { 1.0 - py } else { py });
        let (x, y) = (sh.x + px * sh.w - cx, sh.y + py * sh.h - cy);
        ((cx + x * cos - y * sin) / w, (cy + x * sin + y * cos) / h)
    };
    Some(paths.into_iter().map(|p| Path { points: p.points.into_iter().map(place).collect(), closed: p.closed }).collect())
}
