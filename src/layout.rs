//! Elements to positioned shapes and glyphs: Taffy places the boxes, cosmic-text breaks and shapes the text.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::{Arc, LazyLock, Mutex};

use cosmic_text::{fontdb, Attrs, Buffer, Family, FeatureTag, FontFeatures, FontSystem, LetterSpacing, Metrics, Shaping, Style as FontStyle, Weight, Wrap};
use taffy::prelude::*;

use crate::eval::{Arrange, Deck, Dim, Element, Figures, Kind, Marker, Origin, Paint, Picture, Rgba, Span, TextAlign, TextStyle};
use crate::fonts::{Face, FontSet};
use crate::Diagnostic;

mod paint;

use paint::Painter;
pub(crate) use paint::{contrast, over};

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    /// The slide.
    pub root: Node,
    /// What the speaker says over it, a paragraph each.
    pub notes: Vec<String>,
}

/// One element as drawn: its box, its own shapes, and the elements it holds, drawn over them.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub kind: &'static str,
    pub origin: Vec<Origin>,
    /// x, y, width, height on the page.
    pub bounds: (f32, f32, f32, f32),
    /// Degrees clockwise around the centre of `bounds`: the element, its shapes and what it holds.
    pub rotate: Option<f32>,
    /// What it holds is cut to `bounds`, with corners of these radii.
    pub clip: Option<Corners>,
    pub items: Vec<Item>,
    pub children: Vec<Node>,
    /// A text: its words as the layout broke them.
    pub text: Option<TextBlock>,
    /// The shadow the leading `items` draw.
    pub shadow: Option<ShadowInfo>,
    pub list: Option<ListInfo>,
    pub table: Option<TableInfo>,
}

/// The words of a text, for a writer that sets text itself instead of placing glyphs.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBlock {
    /// The room for the words: the box inside its padding.
    pub inner: (f32, f32, f32, f32),
    /// Top, right, bottom, left.
    pub padding: [f32; 4],
    pub align: TextAlign,
    /// One paragraph for each hard line break, made of the lines it was broken into.
    pub paragraphs: Vec<Vec<TextLine>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    pub baseline: f32,
    pub height: f32,
    pub pieces: Vec<Piece>,
}

/// Words of one face and one style on one line; a space that ends the line is not in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub text: String,
    pub face: fontdb::ID,
    pub size: f32,
    pub color: Rgba,
    pub opacity: f32,
    pub underline: Option<Rgba>,
    pub strike: Option<Rgba>,
    /// Extra room after each letter, in em.
    pub tracking: f32,
    /// The slide's number, which a writer with a field for it can leave to the program that shows the slides.
    pub slide_number: bool,
}

/// A shadow drawn as `layers` shapes at the start of a node's `items`.
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowInfo {
    pub blur: f32,
    pub dy: f32,
    pub color: Rgba,
    pub opacity: f32,
    pub layers: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListInfo {
    pub marker: Marker,
    pub color: Rgba,
    /// Between items, between marker and item.
    pub gap: (f32, f32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TableInfo {
    /// Where each column starts on the page, and how wide it is.
    pub columns: Vec<(f32, f32)>,
}

/// An element a person can pick on a slide: the deck line it comes from, its box, and the one it sits in.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub line: usize,
    pub kind: &'static str,
    pub bounds: (f32, f32, f32, f32),
    pub parent: Option<usize>,
}

/// A text on a slide, with its words as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Words {
    pub line: usize,
    pub bounds: (f32, f32, f32, f32),
    pub text: String,
}

impl Page {
    /// The elements one can pick, outermost first, and the texts apart with their words. What a definition draws is
    /// picked as its call.
    pub fn outline(&self) -> (Vec<Pick>, Vec<Words>) {
        fn walk(n: &Node, parent: Option<usize>, picks: &mut Vec<Pick>, words: &mut Vec<Words>) {
            let line = n.origin.first().filter(|o| o.file.is_empty()).map(|o| o.line);
            let mut here = parent;
            if let Some(l) = line
                && parent.is_none_or(|p| picks[p].line != l)
            {
                picks.push(Pick { line: l, kind: n.kind, bounds: n.bounds, parent });
                here = Some(picks.len() - 1);
            }
            if n.kind == "text"
                && let Some(l) = line
            {
                let text: Vec<&str> = n.items.iter().filter_map(|i| if let Item::Text(t) = i { Some(t.text.as_str()) } else { None }).collect();
                words.push(Words { line: l, bounds: n.bounds, text: text.join(" ") });
            }
            for c in &n.children {
                walk(c, here, picks, words);
            }
        }
        let (mut picks, mut words) = (Vec::new(), Vec::new());
        walk(&self.root, None, &mut picks, &mut words);
        (picks, words)
    }
}

impl Node {
    /// Every point `p` becomes `to + p * k`, and every length `k` times as long: the node, its shapes, what it holds.
    pub(crate) fn scale(&mut self, k: f32, to: (f32, f32)) {
        let pt = |x: f32, y: f32| (to.0 + x * k, to.1 + y * k);
        let bx = |(x, y, w, h): (f32, f32, f32, f32)| {
            let (x, y) = pt(x, y);
            (x, y, w * k, h * k)
        };
        let stroke = |s: &mut Option<Stroke>| {
            if let Some(s) = s {
                s.width *= k;
                s.dash = s.dash.map(|(a, b)| (a * k, b * k));
            }
        };
        self.bounds = bx(self.bounds);
        self.clip = self.clip.map(|r| r.map(|v| v * k));
        if let Some(t) = &mut self.text {
            t.inner = bx(t.inner);
            t.padding = t.padding.map(|v| v * k);
            for line in t.paragraphs.iter_mut().flatten() {
                line.baseline = pt(0.0, line.baseline).1;
                line.height *= k;
                line.pieces.iter_mut().for_each(|p| p.size *= k);
            }
        }
        if let Some(s) = &mut self.shadow {
            s.blur *= k;
            s.dy *= k;
        }
        if let Some(l) = &mut self.list {
            l.gap = (l.gap.0 * k, l.gap.1 * k);
        }
        if let Some(t) = &mut self.table {
            t.columns.iter_mut().for_each(|(x, w)| (*x, *w) = (pt(*x, 0.0).0, *w * k));
        }
        for item in &mut self.items {
            match item {
                Item::Rect { x, y, w, h, radius, stroke: s, .. } => {
                    (*x, *y, *w, *h) = bx((*x, *y, *w, *h));
                    *radius = radius.map(|v| v * k);
                    stroke(s);
                }
                Item::Ellipse { x, y, w, h, stroke: s, .. } => {
                    (*x, *y, *w, *h) = bx((*x, *y, *w, *h));
                    stroke(s);
                }
                Item::Path { cmds, stroke: s, bbox, .. } => {
                    for c in cmds.iter_mut() {
                        *c = match *c {
                            Cmd::Move(a, b) => {
                                let (a, b) = pt(a, b);
                                Cmd::Move(a, b)
                            }
                            Cmd::Line(a, b) => {
                                let (a, b) = pt(a, b);
                                Cmd::Line(a, b)
                            }
                            Cmd::Cubic(a, b, c, d, e, f) => {
                                let ((a, b), (c, d), (e, f)) = (pt(a, b), pt(c, d), pt(e, f));
                                Cmd::Cubic(a, b, c, d, e, f)
                            }
                            Cmd::Close => Cmd::Close,
                        };
                    }
                    stroke(s);
                    *bbox = bx(*bbox);
                }
                Item::Text(t) => {
                    (t.x, t.baseline) = pt(t.x, t.baseline);
                    t.size *= k;
                    for g in &mut t.glyphs {
                        g.x = to.0 + g.x * k;
                        g.advance *= k;
                    }
                }
                Item::Image { bbox, draw, radius, .. } => {
                    *bbox = bx(*bbox);
                    *draw = bx(*draw);
                    *radius = radius.map(|v| v * k);
                }
            }
        }
        self.children.iter_mut().for_each(|c| c.scale(k, to));
    }
}

/// Radii of the corners: top left, top right, bottom right, bottom left.
pub type Corners = [f32; 4];

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Rect { x: f32, y: f32, w: f32, h: f32, radius: Corners, fill: Option<Paint>, stroke: Option<Stroke>, opacity: f32 },
    Ellipse { x: f32, y: f32, w: f32, h: f32, fill: Option<Paint>, stroke: Option<Stroke>, opacity: f32 },
    /// `bbox` is the element's box, which gradients span.
    Path { cmds: Vec<Cmd>, fill: Option<Paint>, stroke: Option<Stroke>, opacity: f32, bbox: (f32, f32, f32, f32) },
    Text(TextRun),
    /// A picture drawn over `draw` and cut to `bbox` with rounded corners; `path` as the deck wrote it.
    Image { bbox: (f32, f32, f32, f32), draw: (f32, f32, f32, f32), radius: Corners, opacity: f32, path: String, data: Picture },
}

/// An outline: its paint, its width, and the length of its dashes and of the gaps between them.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub paint: Paint,
    pub width: f32,
    pub dash: Option<(f32, f32)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cmd {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

/// Glyphs of one font, one style, on one line.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRun {
    pub x: f32,
    pub baseline: f32,
    pub size: f32,
    pub face: fontdb::ID,
    pub color: Rgba,
    pub opacity: f32,
    pub text: String,
    pub glyphs: Vec<Glyph>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    pub id: u16,
    /// Absolute position of the glyph's origin.
    pub x: f32,
    pub advance: f32,
    /// Byte range of the glyph's characters in `TextRun::text`.
    pub start: usize,
    pub end: usize,
}

struct TextNode {
    spans: Vec<Span>,
    align: TextAlign,
}

/// What a leaf measures itself by.
enum Leaf {
    Text(TextNode),
    /// Width divided by height, or `None` for a photo that fills the cell of its stack, at whatever size the cell has.
    Picture(Option<f32>),
    /// An element drawn this many times as large: laid out on its own, at its own size, then scaled.
    Scaled(Box<Element>, f32),
}

/// An element laid out on its own: its tree of boxes and what its leaves measure.
struct Laid {
    tree: TaffyTree<usize>,
    root: LNode,
    leaves: Vec<Leaf>,
}

/// Lays an element out in the room given; `page` makes it a slide, as large as the page.
fn lay_out(el: &Element, room: Size<AvailableSpace>, page: Option<(f32, f32)>, fs: &mut FontSystem) -> taffy::TaffyResult<Laid> {
    let mut tree: TaffyTree<usize> = TaffyTree::new();
    let mut leaves = Vec::new();
    let root = build(el, &mut tree, &mut leaves, None, page)?;
    let run = |tree: &mut TaffyTree<usize>, fs: &mut FontSystem| {
        tree.compute_layout_with_measure(root.id, room, |inputs, _id, ctx, style| {
            taffy::compute_leaf_layout(inputs, style, |_, _| 0.0, |known, avail| measure_leaf(&leaves, fs, ctx.as_deref().copied(), known, avail))
        })
    };
    run(&mut tree, fs)?;
    // Taffy sizes a grid's rows with its items' max_w left out, so their text is measured too wide: once the widths
    // are known, they are written down and the element is laid out again.
    if settle(el, &root, &mut tree, false) {
        run(&mut tree, fs)?;
    }
    Ok(Laid { tree, root, leaves })
}

/// The room inside a scaled element, in its own pixels.
fn unscaled(a: AvailableSpace, k: f32) -> AvailableSpace {
    match a {
        AvailableSpace::Definite(v) => AvailableSpace::Definite(v / k),
        other => other,
    }
}

fn measure_leaf(leaves: &[Leaf], fs: &mut FontSystem, ctx: Option<usize>, known: Size<Option<f32>>, avail: Size<AvailableSpace>) -> Size<f32> {
    let Some(i) = ctx else { return Size::ZERO };
    if let Size { width: Some(w), height: Some(h) } = known {
        return Size { width: w, height: h };
    }
    let text = match &leaves[i] {
        Leaf::Text(t) => t,
        // A photo can be cut to any size, so it asks for nothing at its smallest: it never makes its parent grow.
        Leaf::Picture(r) => {
            let least = |a: AvailableSpace, v: f32| if a == AvailableSpace::MinContent { 0.0 } else { v };
            return match (known, r) {
                (Size { width: Some(w), height: None }, Some(r)) => Size { width: w, height: least(avail.height, w / r) },
                (Size { width: None, height: Some(h) }, Some(r)) => Size { width: least(avail.width, h * r), height: h },
                _ => Size { width: known.width.unwrap_or(0.0), height: known.height.unwrap_or(0.0) },
            };
        }
        Leaf::Scaled(el, k) => {
            let room = Size {
                width: known.width.map_or(unscaled(avail.width, *k), |w| AvailableSpace::Definite(w / k)),
                height: known.height.map_or(unscaled(avail.height, *k), |h| AvailableSpace::Definite(h / k)),
            };
            let Ok(laid) = lay_out(el, room, None, fs) else { return Size::ZERO };
            let size = laid.tree.layout(laid.root.id).map_or(Size::ZERO, |l| l.size);
            return Size { width: known.width.unwrap_or(size.width * k), height: known.height.unwrap_or(size.height * k) };
        }
    };
    // The lines break inside the padding: Taffy gives a known width with the padding in it, and the room it leaves
    // without.
    let width = match avail.width {
        AvailableSpace::Definite(w) => Some(w),
        AvailableSpace::MinContent => Some(0.0),
        AvailableSpace::MaxContent => known.width,
    };
    let (w, h) = measure(fs, text, width);
    Size { width: known.width.unwrap_or((w + 1.0).ceil()), height: known.height.unwrap_or(h) }
}

struct LNode {
    id: NodeId,
    children: Vec<LNode>,
    /// A table's row: its children are laid out in the table, not in it.
    cells_of_parent: bool,
    /// A list's markers, drawn as its own text.
    markers: Vec<NodeId>,
}

impl LNode {
    fn leaf(id: NodeId) -> Self {
        LNode { id, children: Vec::new(), cells_of_parent: false, markers: Vec::new() }
    }
}

/// The pages, the warnings, and the slides not drawn because of an error: the page each would be, and its line.
pub fn layout(deck: &Deck, fonts: &mut FontSet) -> (Vec<Page>, Vec<Diagnostic>, Vec<(usize, usize)>) {
    let mut pages = Vec::new();
    let mut diags = Vec::new();
    let mut missing = Vec::new();
    let mut failed = deck.failed.iter().peekable();
    for (n, slide) in deck.slides.iter().enumerate() {
        while let Some(&(_, line)) = failed.next_if(|(before, _)| *before <= n) {
            missing.push((pages.len(), line));
        }
        let room = Size { width: AvailableSpace::Definite(deck.width), height: AvailableSpace::Definite(deck.height) };
        let laid = match lay_out(slide, room, Some((deck.width, deck.height)), &mut fonts.system) {
            Ok(l) => l,
            Err(e) => {
                let d = slide.diagnostic(format!("layout failed: {e}"), false);
                missing.push((pages.len(), d.line));
                diags.push(d);
                continue;
            }
        };
        let mut painter = Painter { tree: &laid.tree, leaves: &laid.leaves, fs: &mut fonts.system, faces: &fonts.faces, diags: &mut diags, page: (deck.width, deck.height), clipped: 0, covers: Vec::new(), floor: 0, base: None, clip: None, pictures: Rc::default() };
        let root = painter.paint(slide, &laid.root, (0.0, 0.0), 1.0);
        pages.push(Page { width: deck.width, height: deck.height, root, notes: slide.notes.clone() });
    }
    missing.extend(failed.map(|&(_, line)| (pages.len(), line)));
    (pages, diags, missing)
}

/// Fixes the width of each child of a grid that has a `max_w` and no `w` at the width it was given; true when any.
fn settle(el: &Element, node: &LNode, tree: &mut TaffyTree<usize>, in_grid: bool) -> bool {
    let mut changed = false;
    if in_grid && el.style.max_w.is_some() && el.style.w.is_none() {
        let width = tree.layout(node.id).map_or(0.0, |l| l.size.width);
        if let Ok(st) = tree.style(node.id) {
            let mut st = st.clone();
            st.size.width = length(width);
            changed = tree.set_style(node.id, st).is_ok();
        }
    }
    let grid = matches!(el.kind, Kind::Stack | Kind::Plot | Kind::Grid(_) | Kind::Table(_) | Kind::List { .. }) || node.cells_of_parent;
    for (child, cnode) in el.children.iter().zip(&node.children) {
        changed |= settle(child, cnode, tree, grid);
    }
    changed
}

/// The size, padding, gap and position an element asks for, before its parent and its kind are considered.
fn boxed(s: &crate::eval::Style) -> Style {
    let mut st = Style {
        size: Size { width: s.w.map_or(auto(), dimension), height: s.h.map_or(auto(), dimension) },
        min_size: Size { width: s.min_w.map_or(auto(), inset), height: s.min_h.map_or(auto(), inset) },
        max_size: Size { width: s.max_w.map_or(auto(), inset), height: s.max_h.map_or(auto(), inset) },
        flex_grow: s.grow.unwrap_or(0.0),
        // As in CSS `flex: 1`: siblings that grow share the space by their weights, not by their content.
        flex_basis: if s.grow.is_some() && s.w.is_none() && s.h.is_none() { length(0.0) } else { auto() },
        flex_shrink: s.shrink.unwrap_or(1.0),
        aspect_ratio: s.ratio,
        padding: Rect { top: length(s.padding[0]), right: length(s.padding[1]), bottom: length(s.padding[2]), left: length(s.padding[3]) },
        gap: Size { width: length(s.gap.1), height: length(s.gap.0) },
        ..Default::default()
    };
    if let Some((x, y)) = s.at {
        st.position = Position::Absolute;
        st.inset = Rect { left: inset(x), top: inset(y), right: auto(), bottom: auto() };
    }
    st
}

/// Puts a laid-out node in a cell of its parent's grid, across `span` columns.
fn cell(tree: &mut TaffyTree<usize>, id: NodeId, row: usize, column: usize, span: usize) -> taffy::TaffyResult<()> {
    let mut st = tree.style(id)?.clone();
    st.grid_row = line(row as i16);
    st.grid_column = Line { start: line(column as i16), end: taffy::style_helpers::span(span as u16) };
    tree.set_style(id, st)
}

fn build(el: &Element, tree: &mut TaffyTree<usize>, leaves: &mut Vec<Leaf>, parent: Option<&Kind>, page: Option<(f32, f32)>) -> taffy::TaffyResult<LNode> {
    let s = &el.style;
    let mut st = boxed(s);
    // A size written along the parent's direction is kept: an icon or a swatch is not squeezed by the text beside it.
    let along = match parent {
        Some(Kind::Row) => s.w,
        Some(Kind::Slide | Kind::Column) => s.h,
        _ => None,
    };
    if s.shrink.is_none() && along.is_some_and(|d| d != Dim::Auto) {
        st.flex_shrink = 0.0;
    }
    // What grows shares the whole room by its weight, from nothing rather than from its content; what does not fit is reported.
    if s.grow.is_some() {
        match parent {
            Some(Kind::Row) if s.min_w.is_none() => st.min_size.width = length(0.0),
            Some(Kind::Slide | Kind::Column) if s.min_h.is_none() => st.min_size.height = length(0.0),
            _ => {}
        }
    }
    if let Some((w, h)) = page {
        st.size = Size { width: length(w), height: length(h) };
    }
    // Where this child sits: the parent's direction says which half of `place` counts.
    match parent {
        Some(Kind::Slide | Kind::Column) => st.align_self = s.place.0.map(items),
        Some(Kind::Row) => st.align_self = s.place.1.map(items),
        Some(Kind::Stack | Kind::Plot | Kind::Grid(_) | Kind::List { .. } | Kind::Table(_)) => {
            if matches!(parent, Some(Kind::Stack | Kind::Plot)) {
                st.grid_row = line(1);
                st.grid_column = line(1);
            }
            st.justify_self = s.place.0.map(items);
            st.align_self = s.place.1.map(items);
            if let Some((fx, fy)) = s.anchor {
                // In the plot's cell at its own size, so percentages are of the plot; the painter moves it onto its point.
                st.justify_self = Some(AlignItems::START);
                st.align_self = Some(AlignItems::START);
                // Between two data points, it is as wide or as tall as they are apart.
                if let Some((ex, ey)) = s.anchor_end {
                    if ex != fx {
                        st.size.width = percent((ex - fx).abs());
                    }
                    if ey != fy {
                        st.size.height = percent((ey - fy).abs());
                    }
                }
            }
        }
        _ => {}
    }
    if let Some(k) = s.scale {
        // Its own size, padding and arrangement belong to it at its own scale; where it sits belongs to its parent.
        let mut inner = el.clone();
        inner.style = crate::eval::Style { scale: None, at: None, grow: None, shrink: None, place: (None, None), anchor: None, anchor_end: None, ..el.style.clone() };
        leaves.push(Leaf::Scaled(Box::new(inner), k));
        let outer = Style {
            position: st.position,
            inset: st.inset,
            flex_grow: st.flex_grow,
            flex_shrink: st.flex_shrink,
            align_self: st.align_self,
            justify_self: st.justify_self,
            grid_row: st.grid_row.clone(),
            grid_column: st.grid_column.clone(),
            ..Default::default()
        };
        let id = tree.new_leaf_with_context(outer, leaves.len() - 1)?;
        return Ok(LNode::leaf(id));
    }
    match &el.kind {
        Kind::Slide | Kind::Column => {
            st.display = Display::Flex;
            st.flex_direction = FlexDirection::Column;
            st.align_items = s.align.map_or(AlignItems::NORMAL, items);
            st.justify_content = s.valign.map_or(JustifyContent::NORMAL, content);
        }
        Kind::Row => {
            st.display = Display::Flex;
            st.flex_direction = FlexDirection::Row;
            st.justify_content = s.align.map_or(JustifyContent::NORMAL, content);
            st.align_items = s.valign.map_or(AlignItems::NORMAL, items);
        }
        Kind::Stack | Kind::Plot | Kind::Grid(_) | Kind::Table(_) => {
            st.display = Display::Grid;
            st.grid_template_columns = match &el.kind {
                // At least nothing rather than at least their content: the weights are exact, and what does not fit is reported.
                Kind::Grid(cols) | Kind::Table(cols) => cols.iter().map(|c| minmax(length(0.0), fr(*c))).collect(),
                _ => vec![fr(1.0)],
            };
            if matches!(el.kind, Kind::Stack | Kind::Plot) {
                st.grid_template_rows = vec![minmax(length(0.0), fr(1.0))];
            }
            if let (Kind::Grid(cols), true) = (&el.kind, s.down) {
                st.grid_template_rows = vec![auto(); el.children.len().div_ceil(cols.len())];
                st.grid_auto_flow = GridAutoFlow::Column;
            }
            st.justify_items = s.align.map_or(AlignItems::NORMAL, items);
            st.align_items = s.valign.map_or(AlignItems::NORMAL, items);
        }
        Kind::Text { spans, align } => {
            leaves.push(Leaf::Text(TextNode { spans: spans.clone(), align: *align }));
            let id = tree.new_leaf_with_context(st, leaves.len() - 1)?;
            return Ok(LNode::leaf(id));
        }
        Kind::List { marker, color } => {
            st.display = Display::Grid;
            st.grid_template_columns = vec![auto(), fr(1.0)];
            let (mut ids, mut children, mut markers) = (Vec::new(), Vec::new(), Vec::new());
            let mut n = 0;
            for (row, item) in el.children.iter().enumerate().map(|(i, c)| (i + 1, c)) {
                let node = build(item, tree, leaves, Some(&el.kind), None)?;
                cell(tree, node.id, row, 2, 1)?;
                if !matches!(item.kind, Kind::List { .. }) {
                    n += 1;
                    if let Some(label) = marker.label(n) {
                        // In the type of the item's first line, so the two share a baseline and a weight.
                        let base = match &item.kind {
                            Kind::Text { spans, .. } => spans[0].style.clone(),
                            _ => el.text.clone(),
                        };
                        let style = TextStyle { italic: false, upper: false, underline: None, strike: None, figures: None, color: color.unwrap_or(el.text.color), ..base };
                        leaves.push(Leaf::Text(TextNode { spans: vec![Span { text: label, style, slide_number: false }], align: TextAlign::Right }));
                        let id = tree.new_leaf_with_context(Style { justify_self: Some(AlignItems::END), align_self: Some(AlignItems::START), ..Default::default() }, leaves.len() - 1)?;
                        cell(tree, id, row, 1, 1)?;
                        ids.push(id);
                        markers.push(id);
                    }
                }
                ids.push(node.id);
                children.push(node);
            }
            let id = tree.new_with_children(st, &ids)?;
            return Ok(LNode { id, children, cells_of_parent: false, markers });
        }
        Kind::Line => {
            let w = el.style.stroke.as_ref().map_or(2.0, |(_, w)| *w);
            // Across a table a line is a rule between rows, as thick as its stroke.
            if s.h.is_none() && (s.w.is_some_and(|d| d != Dim::Auto) || matches!(parent, Some(Kind::Table(_)))) {
                st.size.height = length(w);
            }
        }
        Kind::Image { size: (iw, ih), .. } => {
            let fills = matches!(parent, Some(Kind::Stack | Kind::Plot)) && s.w.is_none() && s.h.is_none() && s.ratio.is_none() && s.anchor.is_none();
            if fills {
                st.justify_self = Some(AlignItems::STRETCH);
                st.align_self = Some(AlignItems::STRETCH);
            }
            leaves.push(Leaf::Picture((!fills).then(|| s.ratio.unwrap_or(*iw as f32 / *ih as f32))));
            st.aspect_ratio = None;
            let id = tree.new_leaf_with_context(st, leaves.len() - 1)?;
            return Ok(LNode::leaf(id));
        }
        Kind::Rect | Kind::Ellipse | Kind::Space | Kind::Poly { .. } | Kind::Arc { .. } => {}
    }
    if let Kind::Table(cols) = &el.kind {
        // The rows' cells are laid out in the table's own grid, so they line up across rows; a row is a box behind them.
        let (mut ids, mut children) = (Vec::new(), Vec::new());
        for (row, child) in el.children.iter().enumerate().map(|(i, c)| (i + 1, c)) {
            if child.kind != Kind::Row {
                let node = build(child, tree, leaves, Some(&el.kind), None)?;
                cell(tree, node.id, row, 1, cols.len())?;
                ids.push(node.id);
                children.push(node);
                continue;
            }
            let mut cells = Vec::new();
            for (column, c) in child.children.iter().enumerate().map(|(i, c)| (i + 1, c)) {
                let node = build(c, tree, leaves, Some(&el.kind), None)?;
                cell(tree, node.id, row, column, 1)?;
                let mut cst = tree.style(node.id)?.clone();
                cst.justify_self = c.style.place.0.or(child.style.align).map(items).or(cst.justify_self);
                cst.align_self = c.style.place.1.or(child.style.valign).map(items).or(cst.align_self);
                tree.set_style(node.id, cst)?;
                ids.push(node.id);
                cells.push(node);
            }
            let box_id = tree.new_leaf(Style { justify_self: Some(AlignItems::STRETCH), align_self: Some(AlignItems::STRETCH), ..boxed(&child.style) })?;
            cell(tree, box_id, row, 1, cols.len())?;
            ids.push(box_id);
            children.push(LNode { id: box_id, children: cells, cells_of_parent: true, markers: Vec::new() });
        }
        let id = tree.new_with_children(st, &ids)?;
        return Ok(LNode { id, children, cells_of_parent: false, markers: Vec::new() });
    }
    let children = el.children.iter().map(|c| build(c, tree, leaves, Some(&el.kind), None)).collect::<taffy::TaffyResult<Vec<_>>>()?;
    let ids: Vec<NodeId> = children.iter().map(|c| c.id).collect();
    let id = tree.new_with_children(st, &ids)?;
    Ok(LNode { id, children, cells_of_parent: false, markers: Vec::new() })
}

fn dimension(d: Dim) -> Dimension {
    match d {
        Dim::Px(v) => length(v),
        Dim::Pct(p) => percent(p / 100.0),
        Dim::Auto => auto(),
    }
}

fn inset(d: Dim) -> LengthPercentageAuto {
    match d {
        Dim::Px(v) => length(v),
        Dim::Pct(p) => percent(p / 100.0),
        Dim::Auto => auto(),
    }
}

/// Placement of children or of one child: the spreading words are refused by the evaluator before this.
fn items(a: Arrange) -> AlignItems {
    match a {
        Arrange::Start => AlignItems::START,
        Arrange::Center => AlignItems::CENTER,
        Arrange::End => AlignItems::END,
        Arrange::Stretch | Arrange::Between | Arrange::Around | Arrange::Evenly => AlignItems::STRETCH,
    }
}

/// Distribution along the direction children follow one another.
fn content(a: Arrange) -> JustifyContent {
    match a {
        Arrange::Start | Arrange::Stretch => JustifyContent::START,
        Arrange::Center => JustifyContent::CENTER,
        Arrange::End => JustifyContent::END,
        Arrange::Between => JustifyContent::SPACE_BETWEEN,
        Arrange::Around => JustifyContent::SPACE_AROUND,
        Arrange::Evenly => JustifyContent::SPACE_EVENLY,
    }
}

fn shape(fs: &mut FontSystem, node: &TextNode, width: Option<f32>) -> Buffer {
    let size = node.spans.iter().map(|s| s.style.size).fold(1.0, f32::max);
    let lead = node.spans.iter().map(|s| s.style.size * s.style.leading).fold(1.0, f32::max);
    let mut buf = Buffer::new(fs, Metrics::new(size, lead));
    // Lines break between words only, so the narrowest a text can be is its longest word.
    buf.set_wrap(Wrap::Word);
    buf.set_size(width, None);
    let attrs: Vec<Attrs> = node
        .spans
        .iter()
        .enumerate()
        .map(|(i, s)| {
            // No ligatures: one glyph per character is what lets the preview's text sit exactly where the PDF's does.
            let mut features = FontFeatures::new();
            features.disable(FeatureTag::STANDARD_LIGATURES).disable(FeatureTag::CONTEXTUAL_LIGATURES);
            match s.style.figures {
                Some(Figures::Lining) => _ = features.enable(FeatureTag::new(b"lnum")),
                Some(Figures::Oldstyle) => _ = features.enable(FeatureTag::new(b"onum")),
                Some(Figures::Tabular) => _ = features.enable(FeatureTag::new(b"lnum")).enable(FeatureTag::new(b"tnum")),
                None => {}
            }
            let mut a = Attrs::new()
                .font_features(features)
                .family(Family::Name(&s.style.font))
                .weight(Weight(s.style.weight))
                .style(if s.style.italic { FontStyle::Italic } else { FontStyle::Normal })
                .metadata(i)
                .metrics(Metrics::new(s.style.size, s.style.size * s.style.leading));
            if s.style.tracking != 0.0 {
                a.letter_spacing_opt = Some(LetterSpacing(s.style.tracking));
            }
            a
        })
        .collect();
    let align = match node.align {
        TextAlign::Left => cosmic_text::Align::Left,
        TextAlign::Center => cosmic_text::Align::Center,
        TextAlign::Right => cosmic_text::Align::Right,
    };
    buf.set_rich_text(node.spans.iter().zip(attrs.iter()).map(|(s, a)| (s.text.as_str(), a.clone())), &Attrs::new(), Shaping::Advanced, Some(align));
    buf.shape_until_scroll(fs, false);
    buf
}

/// The text broken into lines at `width`; with `balance`, at the narrowest width that keeps as many lines, so they come
/// out even. Also the width the lines were broken at.
fn lines(fs: &mut FontSystem, node: &TextNode, width: Option<f32>) -> (Buffer, Option<f32>) {
    let buf = shape(fs, node, width);
    let (Some(w), true) = (width, node.spans.first().is_some_and(|s| s.style.balance)) else { return (buf, width) };
    let count = buf.layout_runs().count();
    if count < 2 {
        return (buf, width);
    }
    let (mut lo, mut hi) = (w / count as f32, w);
    for _ in 0..12 {
        let mid = (lo + hi) / 2.0;
        if shape(fs, node, Some(mid)).layout_runs().count() > count {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (shape(fs, node, Some(hi)), Some(hi))
}

fn measure(fs: &mut FontSystem, node: &TextNode, width: Option<f32>) -> (f32, f32) {
    let (buf, _) = lines(fs, node, width);
    let w = buf.layout_runs().map(|r| r.line_w).fold(0.0, f32::max);
    let h = buf.layout_runs().last().map_or(0.0, |r| r.line_top + r.line_height);
    (w, h)
}

/// Straight segments, or a Catmull-Rom curve through the points.
fn segments(p: &[(f32, f32)], smooth: bool) -> Vec<Cmd> {
    if !smooth {
        return p[1..].iter().map(|(x, y)| Cmd::Line(*x, *y)).collect();
    }
    (0..p.len() - 1)
        .map(|i| {
            let p0 = p[i.saturating_sub(1)];
            let (p1, p2) = (p[i], p[i + 1]);
            let p3 = p[(i + 2).min(p.len() - 1)];
            Cmd::Cubic(p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0, p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0, p2.0, p2.1)
        })
        .collect()
}

/// The point at `angle` degrees, clockwise from the top, on a circle.
fn on_circle((cx, cy): (f32, f32), radius: f32, angle: f32) -> (f32, f32) {
    let t = angle.to_radians();
    (cx + radius * t.sin(), cy - radius * t.cos())
}

/// A circle's arc from angle `a` to angle `b`, in Bézier quarter-turns at most.
fn curve(out: &mut Vec<Cmd>, c: (f32, f32), radius: f32, a: f32, b: f32) {
    let n = ((b - a).abs() / 90.0).ceil().max(1.0) as usize;
    let step = (b - a) / n as f32;
    for i in 0..n {
        let (s0, s1) = (a + step * i as f32, a + step * (i + 1) as f32);
        let k = 4.0 / 3.0 * ((s1 - s0).to_radians() / 4.0).tan() * radius;
        let (p0, p3) = (on_circle(c, radius, s0), on_circle(c, radius, s1));
        let (t0, t1) = (s0.to_radians(), s1.to_radians());
        out.push(Cmd::Cubic(p0.0 + k * t0.cos(), p0.1 + k * t0.sin(), p3.0 - k * t1.cos(), p3.1 - k * t1.sin(), p3.0, p3.1));
    }
}

/// A wedge or a ring between two angles; a whole turn is a disc, or a ring drawn as two circles, with no seam; `round`
/// ends a ring in half circles.
#[allow(clippy::too_many_arguments)]
fn arc(x: f32, y: f32, w: f32, h: f32, from: f32, to: f32, thick: Option<f32>, round: bool) -> Vec<Cmd> {
    let c = (x + w / 2.0, y + h / 2.0);
    let r = w.min(h) / 2.0;
    let mv = |p: (f32, f32)| Cmd::Move(p.0, p.1);
    let mut cmds = vec![mv(on_circle(c, r, from))];
    if (to - from).abs() >= 360.0 {
        curve(&mut cmds, c, r, from, from + 360.0);
        cmds.push(Cmd::Close);
        if let Some(t) = thick {
            // The inner circle the other way round, so it cuts the hole.
            let inner = (r - t).max(0.0);
            cmds.push(mv(on_circle(c, inner, from)));
            curve(&mut cmds, c, inner, from + 360.0, from);
            cmds.push(Cmd::Close);
        }
        return cmds;
    }
    curve(&mut cmds, c, r, from, to);
    let Some(t) = thick else {
        cmds.extend([Cmd::Line(c.0, c.1), Cmd::Close]);
        return cmds;
    };
    let inner = (r - t).max(0.0);
    let turn = (to - from).signum();
    if round {
        // Each end a half circle, bulging forward at the end and back at the start.
        curve(&mut cmds, on_circle(c, r - t / 2.0, to), t / 2.0, to, to + 180.0 * turn);
    } else {
        let e = on_circle(c, inner, to);
        cmds.push(Cmd::Line(e.0, e.1));
    }
    curve(&mut cmds, c, inner, to, from);
    if round {
        curve(&mut cmds, on_circle(c, r - t / 2.0, from), t / 2.0, from + 180.0 * turn, from + 360.0 * turn);
    }
    cmds.push(Cmd::Close);
    cmds
}

#[cfg(test)]
mod tests;
