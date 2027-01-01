//! What the reader finds in a .pptx, in pixels (1 px = 6350 EMU) and with every inherited value already resolved.

use super::color::Color;

#[derive(Clone, PartialEq, Debug)]
pub enum Paint {
    Solid(Color),
    /// `angle` as in CSS: 0 points up, 90 right.
    Linear { angle: f64, stops: Vec<(f64, Color)> },
    Radial { stops: Vec<(f64, Color)> },
    /// `rect`: where the whole picture lands in the shape's box, as its left, top, width and height in fractions of the
    /// box; `[0, 0, 1, 1]` fills it, and a picture that reaches past the box is cut by it.
    Image { media: String, alpha: f64, rect: [f64; 4] },
}

#[derive(Clone, PartialEq, Debug)]
pub struct Stroke {
    pub width: f64,
    pub paint: Paint,
    /// Dash length and gap in pixels.
    pub dash: Option<(f64, f64)>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Shadow {
    pub blur: f64,
    pub offset: f64,
    pub color: Color,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Path {
    /// Points in the shape's box, 0 to 1 across and down; a curve is already cut into short lines.
    pub points: Vec<(f64, f64)>,
    pub closed: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    pub media: String,
    /// Fractions of the picture cut off at the left, top, right and bottom.
    pub crop: [f64; 4],
    pub radius: f64,
    pub alpha: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Geom {
    Rect,
    /// Radii: top left, top right, bottom right, bottom left.
    Round([f64; 4]),
    Ellipse,
    Line,
    Poly(Vec<Path>),
    /// Degrees clockwise from the top; `thick` is the ring width.
    Arc { from: f64, to: f64, thick: Option<f64> },
    Picture(Picture),
    Table(Table),
    /// The children sit in the group's box, from its top left corner.
    Group(Vec<Shape>),
    /// A chart, an embedded object or a picture the language cannot draw: a labelled frame.
    Frame(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Anchor {
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, PartialEq, Debug)]
pub struct RunStyle {
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub upper: bool,
    pub color: Color,
    /// The family as the deck names it; the emitter maps it to a built-in one.
    pub font: String,
    /// Letter spacing in em.
    pub tracking: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Run {
    pub text: String,
    pub style: RunStyle,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Bullet {
    None,
    Char(String),
    /// Numbered; the flag says the numbering is not the plain `1.` kind.
    Number(bool),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Para {
    pub runs: Vec<Run>,
    pub align: Align,
    pub level: usize,
    pub bullet: Bullet,
    pub bullet_color: Option<Color>,
    /// Left edge of the text and of the first line's marker, from the box's inner edge.
    pub text_x: f64,
    pub marker_x: f64,
    /// Line height as a multiple of the size.
    pub leading: f64,
    pub before: f64,
    pub after: f64,
    /// Size of the paragraph's last run or its default, for an empty paragraph.
    pub size: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Text {
    pub paras: Vec<Para>,
    /// Left, top, right and bottom.
    pub inset: [f64; 4],
    pub anchor: Anchor,
    pub wrap: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Cell {
    pub text: Option<Text>,
    pub fill: Option<Paint>,
    pub bottom: Option<Stroke>,
    pub anchor: Anchor,
    pub inset: [f64; 4],
    /// Columns and rows this cell covers; zero for a cell covered by another.
    pub span: (usize, usize),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Table {
    pub columns: Vec<f64>,
    pub rows: Vec<(f64, Vec<Cell>)>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Shape {
    pub descr: Option<String>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rotate: f64,
    pub flip_h: bool,
    pub flip_v: bool,
    pub geom: Geom,
    pub fill: Option<Paint>,
    pub stroke: Option<Stroke>,
    pub shadow: Option<Shadow>,
    pub text: Option<Text>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LossKind {
    Dropped,
    Approximated,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Loss {
    /// From 1; 0 for the deck as a whole.
    pub slide: usize,
    pub kind: LossKind,
    pub what: String,
    pub detail: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Layout {
    pub name: String,
    pub master: usize,
    /// Whether the master's own shapes show under this layout's.
    pub shows_master: bool,
    pub shapes: Vec<Shape>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Slide {
    pub layout: Option<usize>,
    /// Whether the master's own shapes show on it.
    pub master_shapes: bool,
    pub fill: Option<Paint>,
    pub shapes: Vec<Shape>,
    pub notes: Vec<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Deck {
    pub width: f64,
    pub height: f64,
    /// The scheme colours by name: `dk1`, `lt1`, `accent1` and so on.
    pub scheme: Vec<(String, Color)>,
    pub font: String,
    pub size: f64,
    pub color: Color,
    pub fill: Option<Paint>,
    /// The decorations (shapes that are not placeholders) of each master.
    pub masters: Vec<Vec<Shape>>,
    pub layouts: Vec<Layout>,
    pub slides: Vec<Slide>,
    /// Picture files by their name under `media/`.
    pub media: Vec<(String, Vec<u8>)>,
    pub losses: Vec<Loss>,
}
