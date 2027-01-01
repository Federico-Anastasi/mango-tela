//! Statements to a tree of elements: variables, tables, loops, conditions, definitions and libraries are resolved here.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use crate::props::{self, Group};
use crate::syntax::{parse, suggestion, Arg, Expr, Prop, Stmt, StrExpr, LITERAL_STAR};
use crate::{Diagnostic, Files};

mod expr;
mod style;

use expr::truthy;

pub type Rgba = [u8; 4];

/// Sets the slide's number apart inside a text's words until `markup` cuts it into a span of its own.
const NUMBER_MARK: char = '\u{E001}';

#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    Solid(Rgba),
    Linear { angle: f32, stops: Vec<Rgba> },
    /// From the centre of the box out to its edge.
    Radial { stops: Vec<Rgba> },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dim {
    Px(f32),
    Pct(f32),
    Auto,
}

/// How children are arranged along one direction, or where one child sits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Arrange {
    Start,
    Center,
    End,
    Stretch,
    Between,
    Around,
    Evenly,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    pub font: String,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    pub color: Rgba,
    pub leading: f32,
    pub tracking: f32,
    pub upper: bool,
    /// Underlined, in the text colour (`Some(None)`) or in its own.
    pub underline: Option<Option<Rgba>>,
    /// Lines broken to even lengths.
    pub balance: bool,
    /// Struck through, in the text colour (`Some(None)`) or in its own.
    pub strike: Option<Option<Rgba>>,
    /// The colour of emphasis here, when not the deck's.
    pub accent: Option<Rgba>,
    /// The OpenType features that shape the digits: `lnum`, `onum`, or `lnum` and `tnum`.
    pub figures: Option<Figures>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Figures {
    Lining,
    Oldstyle,
    Tabular,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub style: TextStyle,
    /// The slide's number, as `{slide_number}` wrote it.
    pub slide_number: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Slide,
    Row,
    Column,
    Stack,
    Grid(Vec<f32>),
    /// Items one under the other, each after its marker drawn in `color` (the text colour when `None`).
    List { marker: Marker, color: Option<Rgba> },
    /// Column weights; the children are rows of cells, or elements that span the table.
    Table(Vec<f32>),
    Plot,
    Text { spans: Vec<Span>, align: TextAlign },
    Rect,
    Ellipse,
    Line,
    Space,
    /// Points in the element's box: 0,0 is its top left corner, 1,1 its bottom right.
    Poly { points: Vec<(f32, f32)>, smooth: bool, closed: bool, area: bool },
    /// Degrees clockwise from the top; without `thick` a wedge, with it a ring.
    Arc { from: f32, to: f32, thick: Option<f32> },
    /// `path` as written, relative to the deck; `size` in pixels of the picture; `cover` or contain.
    Image { path: String, data: Picture, size: (u32, u32), cover: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Marker {
    Text(String),
    Number,
    None,
}

impl Marker {
    /// What goes before the `n`th item, counting from 1.
    pub fn label(&self, n: usize) -> Option<String> {
        match self {
            Marker::Text(t) => Some(t.clone()),
            Marker::Number => Some(format!("{n}.")),
            Marker::None => None,
        }
    }
}

/// The bytes of an image file, shown by their length.
#[derive(Clone, PartialEq)]
pub struct Picture(pub Arc<[u8]>);

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} bytes", self.0.len())
    }
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Slide => "slide",
            Kind::Row => "row",
            Kind::Column => "column",
            Kind::Stack => "stack",
            Kind::Grid(_) => "grid",
            Kind::List { .. } => "list",
            Kind::Table(_) => "table",
            Kind::Plot => "plot",
            Kind::Text { .. } => "text",
            Kind::Rect => "rect",
            Kind::Ellipse => "ellipse",
            Kind::Line => "line",
            Kind::Space => "space",
            Kind::Poly { .. } => "poly",
            Kind::Arc { .. } => "arc",
            Kind::Image { .. } => "image",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Style {
    pub w: Option<Dim>,
    pub h: Option<Dim>,
    pub min_w: Option<Dim>,
    pub max_w: Option<Dim>,
    pub min_h: Option<Dim>,
    pub max_h: Option<Dim>,
    pub grow: Option<f32>,
    pub shrink: Option<f32>,
    pub ratio: Option<f32>,
    /// Top, right, bottom, left.
    pub padding: [f32; 4],
    pub at: Option<(Dim, Dim)>,
    /// The second corner written after `at`, for a box between two data points.
    pub corner: Option<(Dim, Dim)>,
    /// In a plot: the data point as a fraction of the plot's box, 0,0 top left.
    pub anchor: Option<(f32, f32)>,
    /// In a plot: the second corner, the same way.
    pub anchor_end: Option<(f32, f32)>,
    /// Where this child sits in its parent, across and down.
    pub place: (Option<Arrange>, Option<Arrange>),
    /// Between rows, between columns.
    pub gap: (f32, f32),
    /// How the children are arranged across and down.
    pub align: Option<Arrange>,
    pub valign: Option<Arrange>,
    /// A grid fills down its columns instead of along its rows.
    pub down: bool,
    pub fill: Option<Paint>,
    pub stroke: Option<(Paint, f32)>,
    /// Length of a dash and of the gap after it.
    pub dash: Option<(f32, f32)>,
    /// Top left, top right, bottom right, bottom left.
    pub radius: [f32; 4],
    pub opacity: Option<f32>,
    /// How many times as large it is drawn, with what it holds.
    pub scale: Option<f32>,
    /// Degrees clockwise around the element's centre; drawing only, the layout does not see it.
    pub rotate: Option<f32>,
    /// Children are cut to the element's rounded box.
    pub clip: bool,
    /// Blur, vertical offset, colour.
    pub shadow: Option<(f32, f32, Rgba)>,
}

/// A line of source: in the deck (`file` empty) or in a library it uses.
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    pub file: Rc<str>,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub kind: Kind,
    pub style: Style,
    /// The text style children inherit; also the colour of a line.
    pub text: TextStyle,
    pub children: Vec<Element>,
    /// Where it was written: the calls of definitions that led to it, from the slide's own line, then its own line.
    pub origin: Vec<Origin>,
    /// On a slide, what the speaker says over it, a paragraph each.
    pub notes: Vec<String>,
}

impl Element {
    /// A message about this element on the last deck line it comes from; written in a library, the message says where.
    pub fn diagnostic(&self, message: impl Into<String>, warning: bool) -> Diagnostic {
        let message = message.into();
        let own = self.origin.last().expect("an element has its own line");
        let deck = self.origin.iter().rev().find(|o| o.file.is_empty()).unwrap_or(own);
        let message = if own.file.is_empty() { message } else { format!("in \"{}\", line {}: {message}", own.file, own.line) };
        Diagnostic { line: deck.line, message, warning }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Deck {
    pub width: f32,
    pub height: f32,
    pub fill: Paint,
    pub accent: Rgba,
    /// The family and colour text starts from.
    pub font: String,
    pub color: Rgba,
    pub slides: Vec<Element>,
    /// The font files the deck and its libraries use, by path.
    pub fonts: Vec<(String, Arc<[u8]>)>,
    /// The definitions the deck can call, by name.
    pub defs: Vec<DefInfo>,
    /// The colours named at the top level of the deck and its libraries, in the order they are written.
    pub palette: Vec<(String, Rgba)>,
    /// The slides left out because of an error: how many slides come before each, and its line.
    pub failed: Vec<(usize, usize)>,
}

/// A definition as the editor shows it: what it is called with, where it was written, what it makes.
#[derive(Debug, Clone, PartialEq)]
pub struct DefInfo {
    pub name: String,
    /// Each value's name, and whether it has a default.
    pub params: Vec<(String, bool)>,
    /// Empty for the deck itself.
    pub file: String,
    pub line: usize,
    /// It places the lines written under its call.
    pub takes_content: bool,
    /// It makes a slide, so it stands at the top level.
    pub makes_slide: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Num(f64),
    Pct(f64),
    Str(String),
    Color(Rgba),
    Bool(bool),
    List(Vec<Value>),
    Record(Vec<(String, Value)>),
    Paint(Paint),
    /// A bare name on an element line that is not a variable: a keyword such as `center` or `bold`.
    Word(String),
    /// What a variable holds when the line that gives it a value failed: its uses stop quietly.
    Poison,
}

impl Value {
    fn type_name(&self) -> &'static str {
        match self {
            Value::Num(_) => "a number",
            Value::Pct(_) => "a percentage",
            Value::Str(_) => "a text",
            Value::Color(_) => "a colour",
            Value::Bool(_) => "true or false",
            Value::List(_) => "a list",
            Value::Record(_) => "a record",
            Value::Paint(_) => "a gradient",
            Value::Word(_) | Value::Poison => "a name",
        }
    }

    fn display(&self) -> String {
        match self {
            Value::Num(n) => format_number(*n, None),
            Value::Pct(n) => format!("{}%", format_number(*n, None)),
            Value::Str(s) | Value::Word(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Color(c) => format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]),
            Value::List(items) => items.iter().map(Value::display).collect::<Vec<_>>().join(", "),
            Value::Record(_) | Value::Paint(_) | Value::Poison => String::from("…"),
        }
    }
}

fn format_number(n: f64, decimals: Option<usize>) -> String {
    match decimals {
        Some(d) => format!("{n:.d$}"),
        None if n.fract() == 0.0 && n.abs() < 1e15 => format!("{}", n as i64),
        None => {
            let s = format!("{n:.4}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        }
    }
}

// Enough for a deck of drawings drawn with tens of thousands of outlines; a loop gone wrong stops here.
const MAX_ELEMENTS: usize = 200_000;
const MAX_STEPS: usize = 200_000;
const MAX_DEPTH: usize = 40;

struct Def {
    /// The file it was written in, and the line.
    file: Rc<str>,
    line: usize,
    params: Vec<(String, Option<Expr>)>,
    body: Vec<Stmt>,
    takes_content: bool,
}

/// The lines written under a call, waiting for the definition's `content`, and where they were written: the scopes,
/// the file and the calls around them.
struct Content {
    stmts: Vec<Stmt>,
    scopes: usize,
    file: Rc<str>,
    calls: usize,
    frames: usize,
}

/// What a child needs to know about the element it is in.
#[derive(Clone)]
struct Parent {
    kind: &'static str,
    /// xrange and yrange of a plot.
    ranges: Option<((f64, f64), (f64, f64))>,
}

struct Eval<'a> {
    scopes: Vec<HashMap<String, Value>>,
    /// Where each running definition's scopes start: names below belong to the caller.
    frames: Vec<usize>,
    /// The scope of each running loop.
    loops: Vec<usize>,
    defs: HashMap<String, Rc<Def>>,
    /// Definitions left out for an error: their uses draw nothing and are not reported again.
    broken: HashSet<String>,
    contents: Vec<Content>,
    parents: Vec<Parent>,
    /// The files being used, to refuse a library that uses itself.
    using: Vec<String>,
    /// The file of the lines being run: empty for the deck.
    here: Rc<str>,
    /// The calls of definitions being run, outermost first.
    calls: Vec<Origin>,
    /// The file of the line where the error being returned was found, set by the innermost statement.
    failed_in: Option<Rc<str>>,
    /// Errors found after the one being returned, each with the file of its line: one run of statements reports all.
    more: Vec<(Diagnostic, Rc<str>)>,
    /// A limit was hit: what runs on stops at the first error instead of repeating it.
    halted: bool,
    files: &'a dyn Files,
    /// The built-in families, then those of the fonts the deck uses.
    families: Vec<String>,
    built_in: &'a [String],
    accent: Rgba,
    /// The number of the slide being made, from 1; 0 outside slides.
    slide_number: usize,
    /// The number of slides, known on a second evaluation of a deck that asks for it.
    slide_count: Option<usize>,
    wants_count: std::cell::Cell<bool>,
    elements: usize,
    steps: usize,
    depth: usize,
    /// The notes of the slides being made, innermost last.
    notes: Vec<Vec<String>>,
    /// The colours the deck and its libraries name at the top level, in the order they are written.
    palette: Vec<(String, Rgba)>,
    /// What compiles but reads wrong, found while elements are made, waiting to be reported.
    warnings: Vec<Diagnostic>,
}

type R<T> = Result<T, Diagnostic>;

/// An error whose cause was already reported: it stops what depends on it and says nothing more.
fn silent() -> Diagnostic {
    Diagnostic::new(0, "")
}

fn report(diags: &mut Vec<Diagnostic>, d: Diagnostic) {
    if !d.message.is_empty() {
        diags.push(d);
    }
}

/// The first error of a run of statements, with the file of its line, waiting to be returned.
type First = Option<(Diagnostic, Option<Rc<str>>)>;

pub fn evaluate(stmts: &[Stmt], files: &dyn Files, families: &[String]) -> (Deck, Vec<Diagnostic>) {
    let (deck, diags, count) = evaluate_once(stmts, files, families, None);
    match count {
        Some(n) => {
            let (deck, diags, _) = evaluate_once(stmts, files, families, Some(n));
            (deck, diags)
        }
        None => (deck, diags),
    }
}

/// With `count` unknown, the third value is the number of slides when the deck asked for it.
fn evaluate_once(stmts: &[Stmt], files: &dyn Files, families: &[String], count: Option<usize>) -> (Deck, Vec<Diagnostic>, Option<usize>) {
    let mut ev = Eval {
        scopes: vec![HashMap::new()],
        frames: Vec::new(),
        loops: Vec::new(),
        defs: HashMap::new(),
        broken: HashSet::new(),
        contents: Vec::new(),
        parents: Vec::new(),
        using: Vec::new(),
        here: Rc::from(""),
        calls: Vec::new(),
        failed_in: None,
        more: Vec::new(),
        halted: false,
        files,
        families: families.to_vec(),
        built_in: families,
        accent: [232, 89, 12, 255],
        slide_number: 0,
        slide_count: count,
        wants_count: std::cell::Cell::new(false),
        elements: 0,
        steps: 0,
        depth: 0,
        notes: Vec::new(),
        palette: Vec::new(),
        warnings: Vec::new(),
    };
    let mut deck = Deck { width: 1920.0, height: 1080.0, fill: Paint::Solid([255, 255, 255, 255]), accent: ev.accent, font: String::new(), color: [0; 4], slides: Vec::new(), fonts: Vec::new(), defs: Vec::new(), palette: Vec::new(), failed: Vec::new() };
    let mut base = TextStyle {
        font: String::from("Inter"),
        size: 32.0,
        weight: 400,
        italic: false,
        color: [17, 17, 17, 255],
        leading: 1.25,
        tracking: 0.0,
        upper: false,
        underline: None,
        balance: false,
        strike: None,
        accent: None,
        figures: None,
    };
    let mut diags = Vec::new();
    for stmt in stmts {
        ev.halted = false;
        if let Err(d) = ev.top(stmt, &mut deck, &mut base, &mut diags) {
            report(&mut diags, d);
        }
        diags.extend(ev.more.drain(..).map(|(d, _)| d));
        diags.append(&mut ev.warnings);
        ev.failed_in = None;
    }
    deck.accent = ev.accent;
    (deck.font, deck.color) = (base.font.clone(), base.color);
    deck.defs = ev
        .defs
        .iter()
        .map(|(name, d)| DefInfo {
            name: name.clone(),
            params: d.params.iter().map(|(p, default)| (p.clone(), default.is_some())).collect(),
            file: d.file.to_string(),
            line: d.line,
            takes_content: d.takes_content,
            makes_slide: matches!(d.body.iter().find(|s| matches!(s, Stmt::Elem { .. })), Some(Stmt::Elem { kind, .. }) if kind == "slide"),
        })
        .collect();
    deck.defs.sort_by(|a, b| a.name.cmp(&b.name));
    deck.palette = std::mem::take(&mut ev.palette);
    let asked = ev.wants_count.get().then_some(ev.slide_number);
    (deck, diags, asked)
}

impl Eval<'_> {
    /// A top-level statement: the deck line, a library, a slide, or what slides use.
    fn top(&mut self, stmt: &Stmt, deck: &mut Deck, base: &mut TextStyle, diags: &mut Vec<Diagnostic>) -> R<()> {
        match stmt {
            Stmt::Deck { props, line } => self.deck(props, *line, deck, base),
            Stmt::Use { path, line } => self.use_file(path, *line, deck, base, diags),
            // The parser has said what is wrong; a slide keeps its place.
            Stmt::Broken { head, name, line, rest } => {
                self.left_out(head, name.as_deref());
                if matches!(head.as_str(), "slide" | "for" | "if") || self.defs.contains_key(head) || self.broken.contains(head) {
                    deck.failed.push((deck.slides.len(), *line));
                }
                // The lines of the block that did read are run for their own errors; what they draw is thrown away.
                let (slides, failed, number) = (deck.slides.len(), deck.failed.len(), self.slide_number);
                for s in rest {
                    if let Err(d) = self.top(s, deck, base, diags) {
                        report(diags, d);
                    }
                    diags.extend(self.more.drain(..).map(|(d, _)| d));
                    self.failed_in = None;
                }
                deck.slides.truncate(slides);
                deck.failed.truncate(failed);
                self.slide_number = number;
                Ok(())
            }
            Stmt::Elem { kind, line, .. } if kind != "slide" && !self.defs.contains_key(kind) && !self.broken.contains(kind) => {
                if props::element(kind).is_some() {
                    return Err(Diagnostic::new(*line, "only slides stand at the top level: put this inside a slide"));
                }
                let known: Vec<&str> = self.defs.keys().map(String::as_str).collect();
                let near = suggestion(kind, &known);
                Err(Diagnostic::new(
                    *line,
                    if props::prop(kind).is_some() {
                        format!("`{kind}` is a property, so no definition is called that{}", self.renamed())
                    } else {
                        format!("`{kind}` is not a definition{near}: at the top level stand slides, and definitions that make them{}", if near.is_empty() { self.renamed() } else { String::new() })
                    },
                ))
            }
            _ => {
                let mut out = Vec::new();
                self.parents.push(Parent { kind: "deck", ranges: None });
                let r = self.stmt(stmt, base, &mut out);
                self.parents.pop();
                for mut slide in out {
                    if slide.kind != Kind::Slide {
                        diags.push(slide.diagnostic("only slides stand at the top level: put this inside a slide", false));
                        continue;
                    }
                    if slide.style.fill.is_none() {
                        slide.style.fill = Some(deck.fill.clone());
                    }
                    deck.slides.push(slide);
                }
                if r.is_err() && matches!(stmt, Stmt::Elem { .. } | Stmt::For { .. } | Stmt::If { .. }) {
                    deck.failed.push((deck.slides.len(), stmt_line(stmt)));
                }
                r
            }
        }
    }

    /// A library: its deck settings, variables and definitions become this deck's. It holds no slides. Its errors are
    /// reported on the `use` line; what it holds besides them is still brought in.
    fn use_file(&mut self, path: &str, line: usize, deck: &mut Deck, base: &mut TextStyle, diags: &mut Vec<Diagnostic>) -> R<()> {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".ttf") || lower.ends_with(".otf") {
            let data = self.file(path, line)?;
            let found = crate::fonts::families_in(&data);
            if found.is_empty() {
                return Err(Diagnostic::new(line, format!("\"{path}\" is not a font this compiler can read: a TrueType or OpenType file")));
            }
            if let Some(f) = found.iter().find(|f| self.built_in.contains(f)) {
                return Err(Diagnostic::warning(line, format!("\"{path}\" is the family \"{f}\", which is built in: the built-in one is drawn")));
            }
            for f in found {
                if !self.families.contains(&f) {
                    self.families.push(f);
                }
            }
            deck.fonts.push((path.to_string(), data));
            return Ok(());
        }
        let instead = if lower.ends_with(".csv") {
            Some(format!("is data, not a library: read it with `let rows = csv(\"{path}\")`"))
        } else if [".png", ".jpg", ".jpeg", ".webp"].iter().any(|e| lower.ends_with(e)) {
            Some(format!("is a picture, not a library: show it with `image \"{path}\"`"))
        } else {
            None
        };
        if let Some(instead) = instead {
            return Err(Diagnostic::new(line, format!("\"{path}\" {instead}, and `use` takes .tela libraries and .ttf or .otf fonts")));
        }
        if self.using.iter().any(|p| p == path) {
            return Err(Diagnostic::new(line, format!("\"{path}\" uses itself, through {}", self.using.join(" → "))));
        }
        let source = self.text_file(path, line)?;
        let (stmts, mut found) = parse(&source);
        self.using.push(path.to_string());
        let here = std::mem::replace(&mut self.here, Rc::from(path));
        for s in &stmts {
            let one = match s {
                Stmt::Deck { .. } | Stmt::Use { .. } | Stmt::Let { .. } | Stmt::Table { .. } | Stmt::Def { .. } => self.top(s, deck, base, &mut found),
                Stmt::Broken { head, name, .. } => {
                    self.left_out(head, name.as_deref());
                    Ok(())
                }
                _ => Err(Diagnostic::new(stmt_line(s), "a library holds settings, variables and definitions, not slides")),
            };
            if let Err(d) = one {
                report(&mut found, d);
            }
            found.extend(self.more.drain(..).map(|(d, _)| d));
            self.failed_in = None;
        }
        self.here = here;
        self.using.pop();
        found.sort_by_key(|d| d.line);
        diags.extend(found.into_iter().map(|d| Diagnostic { line, message: format!("in \"{path}\", line {}: {}", d.line, d.message), warning: d.warning }));
        Ok(())
    }

    fn deck(&mut self, props: &[Prop], line: usize, deck: &mut Deck, base: &mut TextStyle) -> R<()> {
        for p in props {
            let def = self.check(p, "deck", line)?;
            let vals = self.prop_values(p, line)?;
            match (def.group, p.key.as_str()) {
                (Group::Text, key) => {
                    if key == "accent" {
                        self.accent = color(&vals[0], line)?;
                    }
                    self.text_prop(base, key, &vals, line)?
                }
                (_, "page") => {
                    deck.width = positive(&vals[0], line, "the page width")?;
                    deck.height = positive(&vals[1], line, "the page height")?;
                }
                (_, "fill") => deck.fill = paint(&vals[0], line)?,
                _ => unreachable!("the property table lets only these onto the deck"),
            }
        }
        Ok(())
    }

    /// The property's description, or an error saying where it belongs.
    fn check(&self, p: &Prop, kind: &str, line: usize) -> R<&'static props::PropDef> {
        let def = props::prop(&p.key).expect("the parser accepts only known properties");
        if !props::applies(def, kind) {
            return Err(Diagnostic::new(line, format!("`{}` does not apply to {kind}: {}", p.key, props::where_it_goes(def))));
        }
        Ok(def)
    }

    /// Where the running definition's scopes start, or 0 outside any: inside `content` the definition is hidden.
    fn frame(&self) -> usize {
        let len = self.scopes.len();
        self.frames.iter().rev().copied().find(|&f| f < len).unwrap_or(0)
    }

    /// The scopes that can be seen from here: the running definition's own, then the deck's.
    fn visible(&self) -> impl Iterator<Item = &HashMap<String, Value>> {
        let frame = self.frame();
        self.scopes[frame..].iter().rev().chain((frame > 0).then(|| &self.scopes[0]))
    }

    fn lookup(&self, name: &str) -> Option<&Value> {
        self.visible().find_map(|s| s.get(name))
    }

    fn set(&mut self, name: &str, v: Value) {
        if self.scopes.len() == 1
            && let Value::Color(c) = v
        {
            self.palette.retain(|(n, _)| n != name);
            self.palette.push((name.to_string(), c));
        }
        self.scopes.last_mut().expect("a scope").insert(name.to_string(), v);
    }

    /// Each turn of a loop has its own scope, so a `let` there naming a variable from outside the loop would make a
    /// new one on every turn and leave the outer one as it was: refused.
    fn new_in_loop(&self, name: &str, line: usize) -> R<()> {
        let len = self.scopes.len();
        let frame = self.frame();
        let Some(lp) = self.loops.iter().rev().copied().find(|&l| (frame..len).contains(&l)) else { return Ok(()) };
        if self.scopes[frame..lp].iter().any(|s| s.contains_key(name)) {
            return Err(Diagnostic::new(line, format!("`{name}` is a variable from outside this loop, and a variable cannot change: each turn would make a new `{name}` and lose it. To add up values use sum(…); otherwise choose another name")));
        }
        Ok(())
    }

    fn file(&self, path: &str, line: usize) -> R<Arc<[u8]>> {
        self.files.read(path).ok_or_else(|| Diagnostic::new(line, format!("no file \"{path}\" next to this deck")))
    }

    fn text_file(&self, path: &str, line: usize) -> R<String> {
        String::from_utf8(self.file(path, line)?.to_vec()).map_err(|_| Diagnostic::new(line, format!("\"{path}\" is not text in UTF-8: save it as UTF-8")))
    }

    fn step(&mut self, line: usize) -> R<()> {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            self.halted = true;
            return Err(Diagnostic::new(line, "too much work: a loop runs too many times"));
        }
        Ok(())
    }

    fn block(&mut self, stmts: &[Stmt], text: &TextStyle, out: &mut Vec<Element>) -> R<()> {
        self.scopes.push(HashMap::new());
        let r = self.run_all(stmts, text, out);
        self.scopes.pop();
        r
    }

    /// Runs every statement, even after one fails, so that all the errors of a run are found at once. The first error
    /// is returned and the others wait in `more`; what the statements after it draw is thrown away.
    fn run_all(&mut self, stmts: &[Stmt], text: &TextStyle, out: &mut Vec<Element>) -> R<()> {
        let mut first = None;
        let mut thrown = Vec::new();
        for s in stmts {
            let target = if first.is_some() { &mut thrown } else { &mut *out };
            let r = self.stmt(s, text, target);
            self.keep(&mut first, r);
            if first.is_some() && self.halted {
                break;
            }
        }
        self.settle(first)
    }

    /// An error of a run of statements: the first one is kept to be returned, a later one is set aside.
    fn keep(&mut self, first: &mut First, r: R<()>) {
        if first.is_some() {
            return self.defer(r);
        }
        if let Err(d) = r {
            *first = Some((d, self.failed_in.take()));
        }
    }

    /// An error that is reported along with another one being returned.
    fn defer(&mut self, r: R<()>) {
        let Err(d) = r else { return };
        let file = self.failed_in.take();
        if !d.message.is_empty() {
            self.more.push((d, file.unwrap_or_else(|| self.here.clone())));
        }
    }

    fn settle(&mut self, first: First) -> R<()> {
        let Some((d, file)) = first else { return Ok(()) };
        self.failed_in = file;
        Err(d)
    }

    /// What an error about a call that names no element and no definition adds: a definition that was renamed leaves its
    /// calls behind.
    fn renamed(&self) -> String {
        let mut defs: Vec<String> = self.defs.keys().map(|d| format!("`{d}`")).collect();
        defs.sort_unstable();
        if defs.is_empty() { String::new() } else { format!("; this deck's definitions are {}: if one was renamed, call it by its new name", defs.join(", ")) }
    }

    /// A line the parser left out: what it would have given a name to is remembered, so its uses stay quiet.
    fn left_out(&mut self, head: &str, name: Option<&str>) {
        match (head, name) {
            ("def", Some(name)) => {
                self.broken.insert(name.to_string());
            }
            ("let", Some(name)) => self.set(name, Value::Poison),
            _ => {}
        }
    }

    fn stmt(&mut self, stmt: &Stmt, text: &TextStyle, out: &mut Vec<Element>) -> R<()> {
        let r = self.run(stmt, text, out);
        if r.is_err() && self.failed_in.is_none() {
            self.failed_in = Some(self.here.clone());
        }
        r
    }

    fn run(&mut self, stmt: &Stmt, text: &TextStyle, out: &mut Vec<Element>) -> R<()> {
        match stmt {
            Stmt::Deck { line, .. } => Err(Diagnostic::new(*line, "deck stands at the top level")),
            Stmt::Use { line, .. } => Err(Diagnostic::new(*line, "use stands at the top level")),
            Stmt::Broken { head, name, .. } => {
                self.left_out(head, name.as_deref());
                Ok(())
            }
            Stmt::Let { name, value, line } => {
                self.new_in_loop(name, *line)?;
                match self.expr(value, *line) {
                    Ok(v) => {
                        self.set(name, v);
                        Ok(())
                    }
                    Err(d) => {
                        self.set(name, Value::Poison);
                        Err(d)
                    }
                }
            }
            Stmt::Table { name, columns, rows, line } => {
                self.new_in_loop(name, *line)?;
                let mut list = Vec::new();
                let mut first = None;
                for (row, row_line) in rows {
                    let rec: R<Vec<_>> = columns
                        .iter()
                        .zip(row)
                        .map(|(c, e)| {
                            let v = match e {
                                Expr::Ident(word) if self.lookup(word).is_none() && word != "true" && word != "false" => Value::Str(word.clone()),
                                _ => self.expr(e, *row_line)?,
                            };
                            Ok((c.clone(), v))
                        })
                        .collect();
                    match rec {
                        Ok(rec) => list.push(Value::Record(rec)),
                        Err(d) => self.keep(&mut first, Err(d)),
                    }
                }
                if first.is_some() {
                    self.set(name, Value::Poison);
                    return self.settle(first);
                }
                self.set(name, Value::List(list));
                Ok(())
            }
            Stmt::Def { name, params, body, line } => {
                if props::element(name).is_some() {
                    return Err(Diagnostic::new(*line, format!("`{name}` is a built-in element: choose another name")));
                }
                // On a call, a property name always starts a property, so it cannot name a value.
                if let Some((p, _)) = params.iter().find(|(p, _)| props::prop(p).is_some()) {
                    return Err(Diagnostic::new(*line, format!("`{p}` is a property name, so it cannot name a value of a definition: choose another name")));
                }
                let takes_content = has_content(body);
                self.defs.insert(name.clone(), Rc::new(Def { file: self.here.clone(), line: *line, params: params.clone(), body: body.clone(), takes_content }));
                Ok(())
            }
            Stmt::For { var, index, iter, body, line } => {
                let listed = match self.expr(iter, *line) {
                    Ok(Value::List(items)) => Ok(items),
                    Ok(Value::Num(n)) if n >= 0.0 => Ok((0..n as usize).map(|i| Value::Num(i as f64)).collect()),
                    Ok(other) => Err(Diagnostic::new(*line, format!("for goes over a list, not {}", other.type_name()))),
                    Err(d) => Err(d),
                };
                // With no list the lines under the loop are run once, their names unknown, to find what else is wrong.
                let (items, mut first): (Vec<Value>, First) = match listed {
                    Ok(items) => (items, None),
                    Err(d) => (vec![Value::Poison], Some((d, None))),
                };
                let unknown = first.is_some();
                let mut thrown = Vec::new();
                for (i, item) in items.into_iter().enumerate() {
                    if let Err(d) = self.step(*line) {
                        self.keep(&mut first, Err(d));
                        break;
                    }
                    self.loops.push(self.scopes.len());
                    self.scopes.push(HashMap::new());
                    self.set(var, item);
                    if let Some(ix) = index {
                        self.set(ix, if unknown { Value::Poison } else { Value::Num(i as f64) });
                    }
                    let target = if first.is_some() { &mut thrown } else { &mut *out };
                    let r = self.run_all(body, text, target);
                    self.scopes.pop();
                    self.loops.pop();
                    self.keep(&mut first, r);
                    if first.is_some() && self.halted {
                        break;
                    }
                }
                self.settle(first)
            }
            Stmt::If { cond, then, otherwise, line } => {
                let c = self.expr(cond, *line)?;
                let branch = if truthy(&c) { then } else { otherwise };
                self.block(branch, text, out)
            }
            Stmt::Content { line } => {
                // The lines under the call see the caller's variables, not the definition's.
                let Some(content) = self.contents.pop() else {
                    return Err(Diagnostic::new(*line, "content goes inside a definition, where the lines under a call should appear"));
                };
                let hidden = self.scopes.split_off(content.scopes);
                let hidden_calls = self.calls.split_off(content.calls);
                let hidden_frames = self.frames.split_off(content.frames);
                let here = std::mem::replace(&mut self.here, content.file.clone());
                let r = self.block(&content.stmts, text, out);
                self.here = here;
                self.frames.extend(hidden_frames);
                self.calls.extend(hidden_calls);
                self.scopes.extend(hidden);
                self.contents.push(content);
                r
            }
            Stmt::Elem { kind, args, props, children, line } => {
                self.elements += 1;
                if self.elements > MAX_ELEMENTS {
                    self.halted = true;
                    return Err(Diagnostic::new(*line, "too many elements"));
                }
                if let Some(def) = self.defs.get(kind).cloned() {
                    return self.call(kind, &def, args, props, children, *line, text, out);
                }
                if self.broken.contains(kind) {
                    return Ok(());
                }
                self.element(kind, args, props, children, *line, text, out)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn element(&mut self, kind: &str, args: &[Arg], props: &[Prop], children: &[Stmt], line: usize, inherited: &TextStyle, out: &mut Vec<Element>) -> R<()> {
        let mut reached = false;
        let r = self.build(kind, args, props, children, line, inherited, out, &mut reached);
        // The line of a container is wrong, but the lines under it are still looked through for their own errors.
        if r.is_err()
            && !reached
            && let Some(edef) = props::element(kind).filter(|e| matches!(e.name, "slide" | "row" | "column" | "stack" | "list" | "grid"))
        {
            let saved = self.failed_in.take();
            let mut thrown = Vec::new();
            self.parents.push(Parent { kind: edef.name, ranges: None });
            if edef.name == "slide" {
                self.notes.push(Vec::new());
            }
            let inner = self.block(children, inherited, &mut thrown);
            if edef.name == "slide" {
                self.notes.pop();
            }
            self.parents.pop();
            self.defer(inner);
            self.failed_in = saved;
        }
        r
    }

    /// An element made from its line; `reached` says whether the lines under it were run.
    #[allow(clippy::too_many_arguments)]
    fn build(&mut self, kind: &str, args: &[Arg], props: &[Prop], children: &[Stmt], line: usize, inherited: &TextStyle, out: &mut Vec<Element>, reached: &mut bool) -> R<()> {
        let Some(edef) = props::element(kind) else {
            let mut defs: Vec<&str> = self.defs.keys().map(String::as_str).collect();
            defs.sort_unstable();
            let known: Vec<&str> = props::ELEMENTS.iter().map(|e| e.name).chain(defs.iter().copied()).collect();
            let near = suggestion(kind, &known);
            if props::prop(kind).is_some() {
                return Err(Diagnostic::new(line, format!("`{kind}` is a property, so no definition is called that{}", self.renamed())));
            }
            if !near.is_empty() {
                return Err(Diagnostic::new(line, format!("`{kind}` is not an element{near}")));
            }
            let elements: Vec<&str> = props::ELEMENTS.iter().map(|e| e.name).filter(|n| !matches!(*n, "slide" | "span")).collect();
            return Err(Diagnostic::new(line, format!("`{kind}` is not an element: the elements are {}{}", elements.join(", "), self.renamed())));
        };
        let kind = edef.name;
        if kind == "slide" {
            self.slide_number += 1;
        }
        if kind == "span" {
            return Err(Diagnostic::new(line, "span goes inside a text"));
        }
        // Text style and a plot's ranges are needed by what the element holds; the rest is applied once it is built,
        // the same way as the properties written on a call.
        let mut text = inherited.clone();
        let (mut xrange, mut yrange) = ((0.0, 1.0), (0.0, 1.0));
        let mut rest = Vec::new();
        for p in props {
            let def = self.check(p, kind, line)?;
            let vals = self.prop_values(p, line)?;
            match (def.group, p.key.as_str()) {
                (Group::Text, key) => self.text_prop(&mut text, key, &vals, line)?,
                (_, "xrange") => xrange = (num(&vals[0], line, "xrange")?, num(&vals[1], line, "xrange")?),
                (_, "yrange") => yrange = (num(&vals[0], line, "yrange")?, num(&vals[1], line, "yrange")?),
                (_, key) => rest.push((key, vals)),
            }
        }
        if xrange.0 == xrange.1 || yrange.0 == yrange.1 {
            return Err(Diagnostic::new(line, "a plot's range needs two different values"));
        }
        let arg_values = args.iter().map(|a| self.expr(&a.value, line)).collect::<R<Vec<_>>>()?;
        if kind == "notes" {
            if !props.is_empty() {
                return Err(Diagnostic::new(line, "notes take only their words, in quotes"));
            }
            let [Value::Str(words)] = arg_values.as_slice() else {
                return Err(Diagnostic::new(line, "notes take their words in quotes: notes \"Start with the number.\""));
            };
            let Some(open) = self.notes.last_mut() else {
                return Err(Diagnostic::new(line, "notes go inside a slide: they are what the speaker says over it"));
            };
            open.push(words.replace(LITERAL_STAR, "*"));
            return Ok(());
        }
        let parent = self.parents.last().cloned();
        let mut twice = None;
        let kind = match kind {
            "slide" => Kind::Slide,
            "row" => Kind::Row,
            "column" => Kind::Column,
            "stack" => Kind::Stack,
            "plot" => Kind::Plot,
            "grid" | "table" => {
                let count = match arg_values.as_slice() {
                    [Value::Num(n)] => *n,
                    [Value::List(items)] => items.len() as f64,
                    _ => 0.0,
                };
                if count > 100.0 {
                    return Err(Diagnostic::new(line, format!("a {kind} has at most 100 columns")));
                }
                let cols = match arg_values.as_slice() {
                    [Value::Num(n)] if *n >= 1.0 => vec![1.0; *n as usize],
                    [Value::List(items)] if !items.is_empty() => items.iter().map(|v| num(v, line, "a column width").map(|n| n as f32)).collect::<R<_>>()?,
                    _ => return Err(Diagnostic::new(line, format!("{kind} needs its columns: `{kind} 3`, or relative widths `{kind} [2, 1]`"))),
                };
                if kind == "grid" { Kind::Grid(cols) } else { Kind::Table(cols) }
            }
            "list" => Kind::List { marker: Marker::Text(String::from("•")), color: None },
            "text" => {
                let mut spans = Vec::new();
                if let [a] = args {
                    spans = markup(&self.text_value(&a.value, line)?, &text, text.accent.unwrap_or(self.accent));
                }
                let written = args.iter().map(|a| &a.value).chain(children.iter().filter_map(|c| match c {
                    Stmt::Elem { kind, args, .. } if kind == "span" => args.first().map(|a| &a.value),
                    _ => None,
                }));
                let mut shown = Vec::new();
                for e in written {
                    match e {
                        Expr::Str(parts) => shown.extend(parts.iter().filter_map(|p| match p {
                            StrExpr::Expr(x) => shown_path(x),
                            StrExpr::Lit(_) => None,
                        })),
                        _ => shown.extend(shown_path(e)),
                    }
                }
                twice = shown.iter().enumerate().find(|(i, p)| shown[..*i].contains(p)).map(|(_, p)| p.clone());
                *reached = true;
                let mut first = None;
                for child in children {
                    match self.span(child, &text, line) {
                        Ok(s) => spans.extend(s),
                        Err(d) => self.keep(&mut first, Err(d)),
                    }
                }
                self.settle(first)?;
                if spans.is_empty() && children.is_empty() && matches!(arg_values.as_slice(), [Value::Str(s)] if s.is_empty()) {
                    // An empty text, such as an optional note from the data, draws nothing.
                    return Ok(());
                }
                if spans.is_empty() {
                    return Err(Diagnostic::new(line, "text needs something to say: text \"…\""));
                }
                Kind::Text { spans, align: TextAlign::Left }
            }
            "rect" => Kind::Rect,
            "ellipse" => Kind::Ellipse,
            "line" => Kind::Line,
            "poly" => {
                let [Value::List(items)] = arg_values.as_slice() else {
                    return Err(Diagnostic::new(line, "poly takes a list of points: poly [[0, 1], [0.5, 0], [1, 1]], poly series(values), or in a plot poly zip(xs, ys)"));
                };
                let ranges = parent.as_ref().and_then(|p| p.ranges);
                let points = items
                    .iter()
                    .map(|p| match p {
                        Value::List(xy) if xy.len() == 2 => {
                            let (x, y) = (num(&xy[0], line, "a point")?, num(&xy[1], line, "a point")?);
                            Ok(match ranges {
                                Some(r) => to_box(x, y, r),
                                None => (x as f32, y as f32),
                            })
                        }
                        _ => Err(Diagnostic::new(line, "each point is a pair [x, y]")),
                    })
                    .collect::<R<Vec<_>>>()?;
                if points.len() < 2 {
                    return Err(Diagnostic::new(line, "poly needs at least two points"));
                }
                Kind::Poly { points, smooth: false, closed: false, area: false }
            }
            "arc" => Kind::Arc { from: 0.0, to: 360.0, thick: None },
            "image" => {
                let [Value::Str(path)] = arg_values.as_slice() else {
                    return Err(Diagnostic::new(line, "image takes a file name in quotes: image \"photo.jpg\""));
                };
                let data = self.file(path, line)?;
                let known = matches!(imagesize::image_type(&data), Ok(imagesize::ImageType::Png | imagesize::ImageType::Jpeg | imagesize::ImageType::Webp));
                let size = imagesize::blob_size(&data).ok().filter(|s| known && s.width > 0 && s.height > 0);
                let Some(size) = size else {
                    return Err(Diagnostic::new(line, format!("\"{path}\" is not a PNG, JPEG or WebP image")));
                };
                Kind::Image { path: path.clone(), data: Picture(data), size: (size.width as u32, size.height as u32), cover: true }
            }
            "space" => Kind::Space,
            _ => unreachable!("every element of the table is built here"),
        };
        if !edef.holds && !children.is_empty() {
            return Err(Diagnostic::new(line, "this element holds nothing: use a stack to put things on it"));
        }
        let mut kids = Vec::new();
        let mut notes = Vec::new();
        let mut first = None;
        // The lines under a text are its spans, already read.
        if !matches!(kind, Kind::Text { .. }) {
            if self.depth == MAX_DEPTH {
                self.halted = true;
                return Err(Diagnostic::new(line, "elements nested too deep"));
            }
            *reached = true;
            let ranges = (kind == Kind::Plot).then_some((xrange, yrange));
            self.depth += 1;
            self.parents.push(Parent { kind: self.name_here(&kind), ranges });
            let slide = kind == Kind::Slide;
            if slide {
                self.notes.push(Vec::new());
            }
            let r = self.block(children, &text, &mut kids);
            notes = if slide { self.notes.pop().unwrap_or_default() } else { Vec::new() };
            self.parents.pop();
            self.depth -= 1;
            self.keep(&mut first, r);
        }
        let mut origin = self.calls.clone();
        origin.push(Origin { file: self.here.clone(), line });
        let mut el = Element { kind, style: Style::default(), text, children: kids, origin, notes };
        // What the line itself asks is checked even when a line under it failed: the two are different mistakes.
        let own = 'own: {
            for (key, vals) in &rest {
                if let Err(d) = self.apply(&mut el, key, vals, line) {
                    break 'own Err(d);
                }
            }
            if let Err(d) = self.anchor(&mut el.style, line) {
                break 'own Err(d);
            }
            if let Kind::Table(_) = &el.kind
                && let Some(stray) = el.children.iter().find(|c| !matches!(c.kind, Kind::Row | Kind::Line | Kind::Rect | Kind::Space))
            {
                break 'own Err(stray.diagnostic(format!("a table holds rows, and lines between them: this {} goes inside a row", stray.kind.name()), false));
            }
            if let Kind::Table(cols) = &el.kind
                && let Some(row) = el.children.iter().find(|r| r.kind == Kind::Row && r.children.len() > cols.len())
            {
                break 'own Err(row.diagnostic(format!("this row has {} cells and the table {} columns", row.children.len(), cols.len()), false));
            }
            Ok(())
        };
        self.keep(&mut first, own);
        self.settle(first)?;
        if matches!(el.kind, Kind::List { .. }) && !rest.iter().any(|(k, _)| *k == "gap") {
            el.style.gap = (el.text.size * 0.4, el.text.size * 0.6);
        }
        if el.kind == Kind::Space && el.style.grow.is_none() {
            el.style.grow = Some(1.0);
        }
        if let Some(path) = twice {
            self.warnings.push(el.diagnostic(format!("the same value, `{path}`, appears twice in this text: show it once"), true));
        }
        if matches!(el.kind, Kind::Rect | Kind::Ellipse | Kind::Line | Kind::Poly { .. } | Kind::Arc { .. }) && props.iter().any(|p| p.key == "size") {
            let name = el.kind.name();
            let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
            self.warnings.push(el.diagnostic(format!("`size` is a font size and does nothing on {article} {name}: a shape takes `w` and `h`, as `{name} w 120 h 120`"), true));
        }
        if el.kind == Kind::Slide {
            // On the finished slide, so a `marker` written on the call of a definition is already applied to its list.
            let mut typed = Vec::new();
            typed_bullets(&el, &mut typed);
            for (item, sign) in typed {
                self.warnings.push(item.diagnostic(format!("the list draws its own bullets: remove the \"{sign}\" at the start of this text"), true));
            }
            let mut numbered = Vec::new();
            numbered_texts(&el, &mut numbered);
            if let [_, second, ..] = numbered.as_slice() {
                let calls = &el.origin[..el.origin.len() - 1];
                let shared = second.origin.iter().zip(calls).take_while(|(o, c)| o == c).count();
                let from = &second.origin[shared.min(second.origin.len() - 1)];
                let at = if from.file.is_empty() { format!("line {}", from.line) } else { format!("\"{}\", line {}", from.file, from.line) };
                self.warnings.push(Diagnostic::warning(el.origin[0].line, format!("this slide draws its number twice, the second at {at}: keep one `{{slide_number}}`")));
            }
        }
        out.push(el);
        Ok(())
    }

    /// A property that is not text style, on a built element: written on it, or on the call of a definition.
    fn apply(&self, el: &mut Element, key: &str, vals: &[Value], line: usize) -> R<()> {
        let kind = self.name_here(&el.kind);
        match (&mut el.kind, key) {
            (Kind::List { marker, color: tint }, "marker") => {
                *marker = match &vals[0] {
                    Value::Str(t) => Marker::Text(t.clone()),
                    Value::Word(w) if w == "number" => Marker::Number,
                    Value::Word(w) if w == "none" => Marker::None,
                    v => return Err(Diagnostic::new(line, format!("a marker is a text in quotes, number or none, not {}", v.display()))),
                };
                *tint = vals.get(1).map(|v| color(v, line)).transpose()?;
            }
            (Kind::Text { align, .. }, "align") => {
                *align = match word(&vals[0], line)?.as_str() {
                    "left" => TextAlign::Left,
                    "center" => TextAlign::Center,
                    "right" => TextAlign::Right,
                    w => return Err(Diagnostic::new(line, format!("the lines of a text align left, center or right, not `{w}`"))),
                }
            }
            (Kind::Poly { smooth, .. }, "smooth") => *smooth = true,
            (Kind::Poly { closed, .. }, "closed") => *closed = true,
            (Kind::Poly { area, .. }, "area") => *area = true,
            (Kind::Arc { from, .. }, "from") => *from = num(&vals[0], line, "from")? as f32,
            (Kind::Arc { to, .. }, "to") => *to = num(&vals[0], line, "to")? as f32,
            (Kind::Arc { thick, .. }, "thick") => *thick = Some(positive(&vals[0], line, "thick")?),
            (Kind::Image { cover, .. }, "fit") => {
                *cover = match word(&vals[0], line)?.as_str() {
                    "cover" => true,
                    "contain" => false,
                    w => return Err(Diagnostic::new(line, format!("an image fits its box by cover or contain, not `{w}`"))),
                }
            }
            _ => self.layout_prop(&mut el.style, kind, key, vals, line)?,
        }
        Ok(())
    }

    /// The name an element of `kind` goes by where it is written: a row inside a table is a row of cells.
    fn name_here(&self, kind: &Kind) -> &'static str {
        match kind {
            Kind::Row if self.parents.last().is_some_and(|p| p.kind == "table") => "table row",
            _ => kind.name(),
        }
    }

    /// In a plot, `at` is a data point: kept as a fraction of the plot, the painter places the element there.
    fn anchor(&self, style: &mut Style, line: usize) -> R<()> {
        let Some(r) = self.parents.last().and_then(|p| p.ranges) else {
            if style.corner.is_some() {
                return Err(Diagnostic::new(line, "two corners are data points: at x1 y1 x2 y2 goes inside a plot"));
            }
            return Ok(());
        };
        let Some((ax, ay)) = style.at else { return Ok(()) };
        let point = |(a, b): (Dim, Dim)| match (a, b) {
            (Dim::Px(x), Dim::Px(y)) => Ok(to_box(x as f64, y as f64, r)),
            _ => Err(Diagnostic::new(line, "in a plot, at takes data values: at 20 4.4")),
        };
        style.anchor = Some(point((ax, ay))?);
        style.anchor_end = style.corner.take().map(point).transpose()?;
        if let (Some((fx, fy)), Some((ex, ey))) = (style.anchor, style.anchor_end)
            && (fx != ex && style.w.is_some() || fy != ey && style.h.is_some())
        {
            return Err(Diagnostic::new(line, "between two points the box takes its size from them: w goes where they share an x, h where they share a y"));
        }
        style.at = None;
        Ok(())
    }

    /// `owner` is the line of the text the child is indented under.
    fn span(&mut self, child: &Stmt, text: &TextStyle, owner: usize) -> R<Vec<Span>> {
        let stray = |line: usize, what: String| Diagnostic::new(line, format!("{what} is indented under the text on line {owner}, so it is read as part of it, and only `span` lines go inside a text: put it at the same indentation as that text"));
        let Stmt::Elem { kind, args, props, line, .. } = child else {
            return Err(stray(stmt_line(child), String::from("this line")));
        };
        if kind != "span" {
            return Err(stray(*line, format!("this `{kind}`")));
        }
        let mut st = text.clone();
        for p in props {
            self.check(p, "span", *line)?;
            let vals = self.prop_values(p, *line)?;
            self.text_prop(&mut st, &p.key, &vals, *line)?;
        }
        let [a] = args.as_slice() else {
            return Err(Diagnostic::new(*line, "span takes one text in quotes"));
        };
        Ok(markup(&self.text_value(&a.value, *line)?, &st, st.accent.unwrap_or(self.accent)))
    }

    #[allow(clippy::too_many_arguments)]
    fn call(&mut self, name: &str, def: &Def, args: &[Arg], props: &[Prop], children: &[Stmt], line: usize, inherited: &TextStyle, out: &mut Vec<Element>) -> R<()> {
        if !children.is_empty() && !def.takes_content {
            return Err(Diagnostic::new(line, format!("`{name}` has no `content` line, so it cannot hold the lines written under it")));
        }
        // Values given by name take their place; the others fill the remaining places in order.
        let mut given: Vec<Option<Value>> = vec![None; def.params.len()];
        let mut in_order = Vec::new();
        for a in args {
            match &a.name {
                Some(n) => match def.params.iter().position(|(p, _)| p == n) {
                    Some(k) => {
                        if given[k].is_some() {
                            return Err(Diagnostic::new(line, format!("`{n}` is given twice")));
                        }
                        given[k] = Some(self.expr(&a.value, line)?);
                    }
                    None => {
                        if self.lookup(n).is_none() {
                            let params: Vec<&str> = def.params.iter().map(|(p, _)| p.as_str()).collect();
                            return Err(Diagnostic::new(line, format!("`{n}` is neither a value of `{name}`{} nor a variable; its values are {}", suggestion(n, &params), params.join(", "))));
                        }
                        in_order.push(Expr::Ident(n.clone()));
                        in_order.push(a.value.clone());
                    }
                },
                None => in_order.push(a.value.clone()),
            }
        }
        let free: Vec<usize> = (0..def.params.len()).filter(|&k| given[k].is_none()).collect();
        if in_order.len() > free.len() {
            return Err(Diagnostic::new(line, format!("`{name}` takes {} values, {} given", def.params.len(), def.params.len() - free.len() + in_order.len())));
        }
        for (k, e) in free.into_iter().zip(&in_order) {
            given[k] = Some(self.expr(e, line)?);
        }
        let mut scope = HashMap::new();
        for ((param, default), v) in def.params.iter().zip(given) {
            let v = match (v, default) {
                (Some(v), _) => v,
                (None, Some(d)) => self.expr(d, line)?,
                (None, None) => {
                    // `num r r.q3` names the value `r`: say so when the caller meant its own variable `r`.
                    let hint: String = args
                        .iter()
                        .filter_map(|a| a.name.as_ref().filter(|n| self.lookup(n).is_some() && def.params.iter().any(|(p, _)| p == *n)))
                        .map(|n| format!("; `{n}` was read as the name of the value `{n}`: to give the variable {n} in order, write ({n})"))
                        .collect();
                    return Err(Diagnostic::new(line, format!("`{name}` needs a value for `{param}`{hint}")));
                }
            };
            scope.insert(param.clone(), v);
        }
        let mut text = inherited.clone();
        let mut outer = Vec::new();
        for p in props {
            let def = props::prop(&p.key).expect("the parser accepts only known properties");
            let vals = self.prop_values(p, line)?;
            if def.group == Group::Text {
                self.text_prop(&mut text, &p.key, &vals, line)?;
            } else {
                outer.push((p, vals));
            }
        }
        if self.depth == MAX_DEPTH {
            self.halted = true;
            return Err(Diagnostic::new(line, format!("`{name}` calls itself too deep")));
        }
        let mark = self.more.len();
        self.depth += 1;
        self.contents.push(Content { stmts: children.to_vec(), scopes: self.scopes.len(), file: self.here.clone(), calls: self.calls.len(), frames: self.frames.len() });
        self.frames.push(self.scopes.len());
        self.scopes.push(scope);
        self.calls.push(Origin { file: self.here.clone(), line });
        let caller = std::mem::replace(&mut self.here, def.file.clone());
        let mut produced = Vec::new();
        let r = self.run_all(&def.body, &text, &mut produced);
        self.here = caller;
        self.calls.pop();
        self.scopes.pop();
        self.frames.pop();
        self.contents.pop();
        self.depth -= 1;
        // An error in the body of a definition from another file is reported on the line that calls it, saying where it
        // is; one in the lines written under the call is already on its own line.
        let moved = |d: &Diagnostic| Diagnostic::new(line, format!("in \"{}\", line {}: {}", def.file, d.line, d.message));
        if def.file != self.here {
            for (d, file) in &mut self.more[mark..] {
                if *file == def.file {
                    *d = moved(d);
                    *file = self.here.clone();
                }
            }
        }
        if let Err(d) = r {
            if d.message.is_empty() || self.failed_in.as_ref() != Some(&def.file) || def.file == self.here {
                return Err(d);
            }
            self.failed_in = Some(self.here.clone());
            return Err(moved(&d));
        }
        // Properties written on the call apply to what the definition produces, as if written on it.
        for el in &mut produced {
            for (p, vals) in &outer {
                self.check(p, el.kind.name(), line)?;
                if props::prop(&p.key).is_some_and(|d| d.group == Group::Plot) {
                    return Err(Diagnostic::new(line, format!("`{}` shapes what is drawn inside the plot, so it goes on the plot itself: give it to the definition as values", p.key)));
                }
                self.apply(el, &p.key, vals, line)?;
            }
            self.anchor(&mut el.style, line)?;
        }
        out.extend(produced);
        Ok(())
    }

    fn prop_values(&self, p: &Prop, line: usize) -> R<Vec<Value>> {
        p.values.iter().map(|e| self.arg(e, line)).collect()
    }
}

fn stmt_line(s: &Stmt) -> usize {
    match s {
        Stmt::Deck { line, .. }
        | Stmt::Let { line, .. }
        | Stmt::Table { line, .. }
        | Stmt::Def { line, .. }
        | Stmt::For { line, .. }
        | Stmt::If { line, .. }
        | Stmt::Elem { line, .. }
        | Stmt::Content { line }
        | Stmt::Use { line, .. }
        | Stmt::Broken { line, .. } => *line,
    }
}

fn num(v: &Value, line: usize, what: &str) -> R<f64> {
    let got = match v {
        Value::Num(n) => return Ok(*n),
        Value::Str(s) => format!("the text \"{s}\""),
        _ => String::from(v.type_name()),
    };
    let what = if what == "a number" { "here" } else { what };
    Err(Diagnostic::new(line, format!("a number is needed {} {what}, not {got}", if what == "here" { "" } else { "for" }).replace("  ", " ")))
}

fn positive(v: &Value, line: usize, what: &str) -> R<f32> {
    let n = num(v, line, what)?;
    if n <= 0.0 {
        return Err(Diagnostic::new(line, format!("{what} must be above zero")));
    }
    Ok(n as f32)
}

fn word(v: &Value, line: usize) -> R<String> {
    match v {
        Value::Word(w) | Value::Str(w) => Ok(w.clone()),
        _ => Err(Diagnostic::new(line, format!("expected a name, not {}", v.type_name()))),
    }
}

fn color(v: &Value, line: usize) -> R<Rgba> {
    match v {
        Value::Color(c) => Ok(*c),
        Value::Word(w) => Err(Diagnostic::new(line, match named_colour(w) {
            Some(hex) => format!("`{w}` is not a colour: write {hex}, or define it once with let {w} = {hex}"),
            None => format!("`{w}` is not a colour: write #RRGGBB, or define it with let"),
        })),
        _ => Err(Diagnostic::new(line, format!("expected a colour, not {}", v.type_name()))),
    }
}

/// The hex of a colour name of CSS that people write as a word.
fn named_colour(word: &str) -> Option<&'static str> {
    const NAMES: &[(&str, &str)] = &[
        ("white", "#FFFFFF"), ("black", "#000000"), ("red", "#FF0000"), ("green", "#008000"), ("blue", "#0000FF"),
        ("yellow", "#FFFF00"), ("orange", "#FFA500"), ("purple", "#800080"), ("pink", "#FFC0CB"), ("gray", "#808080"),
        ("grey", "#808080"), ("navy", "#000080"), ("teal", "#008080"), ("brown", "#A52A2A"), ("silver", "#C0C0C0"),
        ("gold", "#FFD700"), ("beige", "#F5F5DC"), ("cyan", "#00FFFF"), ("magenta", "#FF00FF"), ("transparent", "#00000000"),
    ];
    NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(word)).map(|(_, hex)| *hex)
}

fn paint(v: &Value, line: usize) -> R<Paint> {
    match v {
        Value::Paint(p) => Ok(p.clone()),
        _ => Ok(Paint::Solid(color(v, line)?)),
    }
}

/// A data point of a plot as a fraction of the plot's box, 0,0 at the top left.
fn to_box(x: f64, y: f64, ((x0, x1), (y0, y1)): ((f64, f64), (f64, f64))) -> (f32, f32) {
    (((x - x0) / (x1 - x0)) as f32, (1.0 - (y - y0) / (y1 - y0)) as f32)
}

/// What a bullet typed at the start of a text looks like.
const BULLET_SIGNS: [char; 6] = ['•', '-', '*', '–', '—', '·'];

/// The texts under `el`, in the order they are drawn, that show the slide's number.
/// The items of lists that draw a marker whose text starts with a bullet sign and a space, with that sign.
fn typed_bullets<'a>(el: &'a Element, out: &mut Vec<(&'a Element, char)>) {
    if let Kind::List { marker: Marker::Text(_) | Marker::Number, .. } = &el.kind {
        for item in &el.children {
            if let Kind::Text { spans, .. } = &item.kind
                && let Some(first) = spans.first()
                && let mut chars = first.text.chars()
                && let Some(sign) = chars.next().filter(|c| BULLET_SIGNS.contains(c))
                && chars.next() == Some(' ')
            {
                out.push((item, sign));
            }
        }
    }
    el.children.iter().for_each(|c| typed_bullets(c, out));
}

fn numbered_texts<'a>(el: &'a Element, out: &mut Vec<&'a Element>) {
    if matches!(&el.kind, Kind::Text { spans, .. } if spans.iter().any(|s| s.slide_number)) {
        out.push(el);
    }
    el.children.iter().for_each(|c| numbered_texts(c, out));
}

/// What a `{…}` in a text shows, when it is a variable, a field or an item of one, formatted or not: two of them
/// with the same path show the same value.
fn shown_path(e: &Expr) -> Option<String> {
    match e {
        Expr::Ident(name) => Some(name.clone()),
        Expr::Member(base, field) => shown_path(base).map(|b| format!("{b}.{field}")),
        Expr::Index(base, at) => match at.as_ref() {
            Expr::Num(n) => shown_path(base).map(|b| format!("{b}[{n}]")),
            _ => None,
        },
        Expr::Call(name, args) if matches!(name.as_str(), "fmt" | "round" | "upper" | "lower") || name == "str" && args.len() == 1 => args.first().and_then(shown_path),
        _ => None,
    }
}

fn has_content(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Content { .. } => true,
        Stmt::For { body, .. } => has_content(body),
        Stmt::If { then, otherwise, .. } => has_content(then) || has_content(otherwise),
        Stmt::Elem { children, .. } => has_content(children),
        _ => false,
    })
}

/// `*word*` takes the accent colour, `**word**` is bold; `\*` is a literal star.
fn markup(s: &str, base: &TextStyle, accent: Rgba) -> Vec<Span> {
    let mut spans = Vec::new();
    let (mut em, mut strong) = (false, false);
    let mut cur = String::new();
    // A star left without its pair, as in `5 * 3`, is a star.
    let mut text: Vec<char> = s.chars().collect();
    let mut singles = Vec::new();
    let mut i = 0;
    while i < text.len() {
        match (text[i], text.get(i + 1)) {
            ('*', Some('*')) => i += 2,
            ('*', _) => {
                singles.push(i);
                i += 1;
            }
            _ => i += 1,
        }
    }
    if singles.len() % 2 == 1 {
        text[singles[singles.len() - 1]] = LITERAL_STAR;
    }
    let mut chars = text.into_iter().peekable();
    let flush = |cur: &mut String, spans: &mut Vec<Span>, em: bool, strong: bool| {
        if cur.is_empty() {
            return;
        }
        let mut st = base.clone();
        if em {
            st.color = accent;
        }
        if strong {
            st.weight = st.weight.max(700);
        }
        let text = std::mem::take(cur).replace(LITERAL_STAR, "*");
        let text = if st.upper { text.to_uppercase() } else { text };
        for (i, part) in text.split(NUMBER_MARK).enumerate().filter(|(_, p)| !p.is_empty()) {
            spans.push(Span { text: part.to_string(), style: st.clone(), slide_number: i % 2 == 1 });
        }
    };
    while let Some(c) = chars.next() {
        if c != '*' {
            cur.push(c);
            continue;
        }
        flush(&mut cur, &mut spans, em, strong);
        if chars.peek() == Some(&'*') {
            chars.next();
            strong = !strong;
        } else {
            em = !em;
        }
    }
    flush(&mut cur, &mut spans, em, strong);
    spans
}

#[cfg(test)]
mod tests;
