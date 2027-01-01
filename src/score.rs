//! How well a deck is made, measured on its laid-out pages without anyone to ask. Two kinds of measure: what must not
//! happen (words over words, words that cannot be read against what is drawn behind them, words off the slide), and
//! how much order there is. A designer lines things up exactly or sets them clearly apart, makes gaps equal or clearly
//! different, picks sizes and colours that are the same or clearly not: "almost" is the mark of a slide made without
//! care, and it is what most of these measures count.

use std::collections::HashMap;

use cosmic_text::fontdb;

use crate::eval::{Paint, Rgba};
use crate::fonts::FontSet;
use crate::layout::{Item, Node, Page};
use crate::Compiled;

/// Closer than this, in pixels of a slide 1920 wide, two edges are the same edge: the eye does not see less.
const SAME: f32 = 2.5;
/// Up to this far apart, two edges look like one edge missed; farther, like a choice.
const ALMOST: f32 = 12.0;
/// The contrast the words need with every part of what is behind them, as WCAG measures it for large text.
const READABLE: f32 = 3.0;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Slide {
    /// What the eye takes as one thing: a text, a picture, a shape, a small drawing made of touching shapes.
    pub elements: usize,
    pub texts: usize,
    /// Pairs of texts whose letters cover each other.
    pub overlaps: usize,
    /// Texts with a line that does not stand out from what is drawn behind it.
    pub low_contrast: usize,
    /// Lines of words that run past the edge of the slide.
    pub off_page: usize,
    /// Pairs of elements whose edges or centres almost line up.
    pub near_lines: usize,
    /// Edges almost on the edge of the slide: neither bleeding off it nor clear of it.
    pub near_edge: usize,
    /// Pairs of gaps between neighbours that are almost equal.
    pub near_gaps: usize,
    /// The share of the slide covered by letters.
    pub ink: f32,
    pub words: usize,
    /// How far the weight of what is drawn sits from the middle: 0 in the middle, 1 in a corner.
    pub balance: f32,
    /// The largest size of text over the size most of the words have.
    pub hierarchy: f32,
    pub smallest: f32,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Report {
    pub slides: Vec<Slide>,
    pub errors: usize,
    pub warnings: usize,
    /// Text sizes used in the deck, and pairs of them almost the same.
    pub sizes: usize,
    pub near_sizes: usize,
    /// Colours of words and shapes, and pairs of them almost the same.
    pub colors: usize,
    pub near_colors: usize,
    /// Pairs of the same element on two slides, a few pixels from each other.
    pub drift: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mark {
    Text,
    Picture,
    Shape,
}

/// Something drawn that the eye takes as one: a text, a picture, a shape. Boxes are x0, y0, x1, y1; a text's box goes
/// from the top of the capitals of its first line to the baseline of its last.
#[derive(Debug, Clone)]
struct Thing {
    mark: Mark,
    b: [f32; 4],
    size: f32,
}

/// One line of words, or the part of it in one style.
struct Run {
    b: [f32; 4],
    color: Rgba,
    opacity: f32,
    size: f32,
    words: usize,
    owner: usize,
}

pub fn score(c: &Compiled, fonts: &FontSet) -> Report {
    let mut caps = HashMap::new();
    let mut sizes: HashMap<u32, usize> = HashMap::new();
    let mut colors: Vec<Rgba> = Vec::new();
    let mut placed: Vec<(usize, Thing)> = Vec::new();
    let mut unit = 1.0;
    let slides = c
        .pages
        .iter()
        .enumerate()
        .map(|(i, page)| {
            let u = page.width / 1920.0;
            unit = u;
            let mut w = Walk { fonts, caps: &mut caps, things: Vec::new(), runs: Vec::new(), colors: &mut colors, area: page.width * page.height };
            w.node(&page.root, [0.0, 0.0, page.width, page.height]);
            let mut runs = w.runs;
            let things = group(w.things, &mut runs, page.width * page.height);
            runs.iter().for_each(|r| *sizes.entry((r.size * 2.0).round() as u32).or_default() += 1);
            let s = slide(page, fonts, &things, &runs, u);
            placed.extend(things.into_iter().map(|t| (i, t)));
            s
        })
        .collect();
    let near = |a: f32, b: f32| between((a - b).abs(), SAME * unit, ALMOST * unit);
    let sizes: Vec<f32> = sizes.keys().map(|k| *k as f32 / 2.0).collect();
    let near_sizes = pairs(&sizes).filter(|&(a, b)| a.max(*b) / a.min(*b) < 1.1).count();
    colors.sort();
    colors.dedup();
    let near_colors = pairs(&colors).filter(|&(a, b)| between(delta_e(*a, *b), 2.0, 10.0)).count();
    let drift = pairs(&placed)
        .filter(|((i, a), (j, b))| {
            // Two titles say different words: texts are alike by their size, other things by their box.
            let boxed = a.mark == Mark::Text || ((a.b[2] - a.b[0] - (b.b[2] - b.b[0])).abs() < 20.0 * unit && (a.b[3] - a.b[1] - (b.b[3] - b.b[1])).abs() < 20.0 * unit);
            let alike = a.mark == b.mark && (a.size - b.size).abs() < 0.5 && boxed;
            let (dx, dy) = ((a.b[0] - b.b[0]).abs(), (a.b[1] - b.b[1]).abs());
            i != j && alike && dx < ALMOST * unit && dy < ALMOST * unit && (near(a.b[0], b.b[0]) || near(a.b[1], b.b[1]))
        })
        .count();
    Report {
        slides,
        errors: c.diagnostics.iter().filter(|d| !d.warning).count(),
        warnings: c.diagnostics.iter().filter(|d| d.warning).count(),
        sizes: sizes.len(),
        near_sizes,
        colors: colors.len(),
        near_colors,
        drift,
    }
}

struct Walk<'a> {
    fonts: &'a FontSet,
    caps: &'a mut HashMap<fontdb::ID, f32>,
    things: Vec<Thing>,
    runs: Vec<Run>,
    colors: &'a mut Vec<Rgba>,
    area: f32,
}

impl Walk<'_> {
    fn node(&mut self, n: &Node, clip: [f32; 4]) {
        // A turned element has no edges to line up, and its words are not where their box says.
        if n.rotate.is_some_and(|r| r.abs() > 0.01) {
            return;
        }
        let bounds = boxed(n.bounds);
        if n.kind == "plot" {
            self.push(Mark::Shape, bounds, clip, 0.0);
            return;
        }
        let skip = n.shadow.as_ref().map_or(0, |s| s.layers).min(n.items.len());
        let (mut shape, mut words): (Option<[f32; 4]>, Option<[f32; 4]>) = (None, None);
        let mut runs = Vec::new();
        for item in &n.items[skip..] {
            match item {
                Item::Text(t) => {
                    let cap = self.cap(t.face) * t.size;
                    let end = t.glyphs.last().map_or(t.x, |g| g.x + g.advance);
                    let b = [t.x, t.baseline - cap, end, t.baseline];
                    words = Some(words.map_or(b, |w| union(w, b)));
                    runs.push(Run { b, color: t.color, opacity: t.opacity, size: t.size, words: t.text.split_whitespace().count(), owner: 0 });
                    self.colors.push(opaque(t.color));
                }
                Item::Image { bbox, draw, opacity, .. } if *opacity > 0.0 => {
                    self.push(Mark::Picture, intersect(boxed(*bbox), boxed(*draw)), clip, 0.0);
                }
                Item::Rect { x, y, w, h, fill, stroke, opacity, .. } | Item::Ellipse { x, y, w, h, fill, stroke, opacity } => {
                    let b = [*x, *y, x + w, y + h];
                    // In a text, a rect not as large as the text is a line under or through its words.
                    if *opacity > 0.0 && (fill.is_some() || stroke.is_some()) && (n.text.is_none() || same_box(b, bounds)) {
                        shape = Some(shape.map_or(b, |s| union(s, b)));
                        self.paint(fill);
                    }
                }
                Item::Path { fill, stroke, opacity, bbox, .. } => {
                    if *opacity > 0.0 && (fill.is_some() || stroke.is_some()) {
                        let b = boxed(*bbox);
                        shape = Some(shape.map_or(b, |s| union(s, b)));
                        self.paint(fill);
                    }
                }
                Item::Image { .. } => {}
            }
        }
        if let Some(b) = shape
            && area(b) < 0.9 * self.area
        {
            self.push(Mark::Shape, b, clip, 0.0);
        }
        if let Some(b) = words {
            let size = runs.iter().map(|r| r.size).fold(0.0, f32::max);
            if self.push(Mark::Text, b, clip, size) {
                let owner = self.things.len() - 1;
                self.runs.extend(runs.into_iter().map(|r| Run { owner, ..r }));
            }
        }
        let inner = if n.clip.is_some() { intersect(clip, bounds) } else { clip };
        n.children.iter().for_each(|c| self.node(c, inner));
    }

    /// What a clip cuts away is not seen; what it cuts away entirely is not there.
    fn push(&mut self, mark: Mark, b: [f32; 4], clip: [f32; 4], size: f32) -> bool {
        let b = if mark == Mark::Text { b } else { intersect(b, clip) };
        if b[2] - b[0] <= 0.0 || b[3] - b[1] <= 0.0 {
            return false;
        }
        self.things.push(Thing { mark, b, size });
        true
    }

    fn paint(&mut self, fill: &Option<Paint>) {
        if let Some(Paint::Solid(c)) = fill {
            self.colors.push(opaque(*c));
        }
    }

    /// The height of the capitals of a face, in em.
    fn cap(&mut self, face: fontdb::ID) -> f32 {
        *self.caps.entry(face).or_insert_with(|| {
            self.fonts
                .system
                .db()
                .with_face_data(face, |data, index| {
                    let f = ttf_parser::Face::parse(data, index).ok()?;
                    Some(f.capital_height()? as f32 / f.units_per_em() as f32)
                })
                .flatten()
                .unwrap_or(0.7)
        })
    }
}

fn slide(page: &Page, fonts: &FontSet, things: &[Thing], runs: &[Run], u: f32) -> Slide {
    let (w, h) = (page.width, page.height);
    let same = |a: f32, b: f32| (a - b).abs() <= SAME * u;
    let near = |a: f32, b: f32| between((a - b).abs(), SAME * u, ALMOST * u);
    let edges = |t: &Thing, axis: usize| [t.b[axis], (t.b[axis] + t.b[axis + 2]) / 2.0, t.b[axis + 2]];
    // On each axis, two elements are lined up if any of their edges or centres meet; only then is a near miss not one.
    // What holds the other is measured by its padding, not by lining up.
    let near_lines = pairs(things)
        .filter(|(a, b)| !contains(a.b, b.b) && !contains(b.b, a.b))
        .map(|(a, b)| {
            (0..2)
                .filter(|&axis| {
                    let (ea, eb) = (edges(a, axis), edges(b, axis));
                    let met = (0..3).any(|k| same(ea[k], eb[k]));
                    !met && (0..3).any(|k| near(ea[k], eb[k]))
                })
                .count()
        })
        .sum();
    let near_edge = things.iter().map(|t| [near(t.b[0], 0.0), near(t.b[1], 0.0), near(t.b[2], w), near(t.b[3], h)].iter().filter(|n| **n).count()).sum();
    let near_gaps = near_gaps(things, 0, w / 4.0, &near) + near_gaps(things, 1, h / 4.0, &near);
    let overlaps = pairs(runs).filter(|(a, b)| a.owner != b.owner && area(intersect(a.b, b.b)) > 0.1 * area(a.b).min(area(b.b))).map(|(a, b)| (a.owner.min(b.owner), a.owner.max(b.owner))).collect::<std::collections::BTreeSet<_>>().len();
    let off_page = runs.iter().filter(|r| r.b[0] < -SAME * u || r.b[1] < -SAME * u || r.b[2] > w + SAME * u || r.b[3] > h + SAME * u).count();
    let low_contrast = contrasts(page, fonts, runs).into_iter().zip(runs).filter(|(c, _)| *c < READABLE).map(|(_, r)| r.owner).collect::<std::collections::BTreeSet<_>>().len();
    let ink = runs.iter().map(|r| area(r.b)).sum::<f32>() / (w * h);
    let words = runs.iter().map(|r| r.words).sum();
    let total: f32 = things.iter().map(|t| area(t.b)).sum();
    let balance = if total > 0.0 {
        let cx = things.iter().map(|t| area(t.b) * (t.b[0] + t.b[2]) / 2.0).sum::<f32>() / total;
        let cy = things.iter().map(|t| area(t.b) * (t.b[1] + t.b[3]) / 2.0).sum::<f32>() / total;
        ((cx - w / 2.0).powi(2) + (cy - h / 2.0).powi(2)).sqrt() / (w * w + h * h).sqrt() * 2.0
    } else {
        0.0
    };
    // The size most of the words have, by the room they take.
    let mut by_size: Vec<(f32, f32)> = Vec::new();
    for r in runs {
        match by_size.iter_mut().find(|(s, _)| (s - r.size).abs() < 0.5) {
            Some((_, a)) => *a += area(r.b),
            None => by_size.push((r.size, area(r.b))),
        }
    }
    let body = by_size.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or(0.0, |b| b.0);
    let largest = runs.iter().map(|r| r.size).fold(0.0, f32::max);
    let smallest = runs.iter().map(|r| r.size).fold(f32::INFINITY, f32::min);
    Slide {
        elements: things.len(),
        texts: things.iter().filter(|t| t.mark == Mark::Text).count(),
        overlaps,
        low_contrast,
        off_page,
        near_lines,
        near_edge,
        near_gaps,
        ink,
        words,
        balance,
        hierarchy: if body > 0.0 { largest / body } else { 0.0 },
        smallest: if smallest.is_finite() { smallest / u } else { 0.0 },
    }
}

/// Small shapes that touch are one drawing, an icon or a mark: its parts are lined up by whoever drew it, not by the
/// slide. Texts keep their places, so the runs still point at them.
fn group(things: Vec<Thing>, runs: &mut [Run], page: f32) -> Vec<Thing> {
    let touch = |a: [f32; 4], b: [f32; 4]| a[0] <= b[2] + 4.0 && b[0] <= a[2] + 4.0 && a[1] <= b[3] + 4.0 && b[1] <= a[3] + 4.0;
    let mut kept = Vec::new();
    let mut parts: Vec<[f32; 4]> = Vec::new();
    let mut moved = vec![0; things.len()];
    for (i, t) in things.into_iter().enumerate() {
        if t.mark == Mark::Shape && area(t.b) < 0.01 * page {
            parts.push(t.b);
        } else {
            moved[i] = kept.len();
            kept.push(t);
        }
    }
    while let Some((i, j)) = pairs_at(parts.len()).find(|&(i, j)| touch(parts[i], parts[j])) {
        parts[i] = union(parts[i], parts[j]);
        parts.remove(j);
    }
    runs.iter_mut().for_each(|r| r.owner = moved[r.owner]);
    kept.extend(parts.into_iter().map(|b| Thing { mark: Mark::Shape, b, size: 0.0 }));
    kept
}

/// Pairs of elements one after the other on an axis, facing each other across it, whose gaps are almost equal: in a
/// list, a column of cards, a row of icons.
fn near_gaps(things: &[Thing], axis: usize, longest: f32, near: &dyn Fn(f32, f32) -> bool) -> usize {
    let across = 1 - axis;
    let facing = |a: &Thing, b: &Thing| a.b[across].max(b.b[across]) < a.b[across + 2].min(b.b[across + 2]);
    let next: Vec<Option<(usize, f32)>> = things
        .iter()
        .map(|a| {
            things
                .iter()
                .enumerate()
                .filter(|(_, b)| facing(a, b) && b.b[axis] >= a.b[axis + 2])
                .map(|(j, b)| (j, b.b[axis] - a.b[axis + 2]))
                .filter(|(_, g)| *g > 0.0 && *g < longest)
                .min_by(|x, y| x.1.total_cmp(&y.1))
        })
        .collect();
    next.iter().filter_map(|n| n.and_then(|(j, g)| next[j].map(|(_, h)| near(g, h)))).filter(|n| *n).count()
}

/// For each line of words, the contrast with the part of what is behind it that it stands out from least: the slide is
/// drawn without its words and read under each line.
fn contrasts(page: &Page, fonts: &FontSet, runs: &[Run]) -> Vec<f32> {
    const SCALE: f32 = 0.5;
    if runs.is_empty() {
        return Vec::new();
    }
    let mut bare = page.clone();
    strip(&mut bare.root);
    let Ok(pixmap) = crate::png::pixmap(&bare, fonts, SCALE) else { return Vec::new() };
    let (pw, ph) = (pixmap.width() as i64, pixmap.height() as i64);
    runs.iter()
        .map(|r| {
            let span = |a: f32, b: f32, most: i64| ((a * SCALE).floor().max(0.0) as i64).min(most)..((b * SCALE).ceil() as i64).clamp(0, most);
            let mut seen: Vec<f32> = span(r.b[1], r.b[3], ph)
                .flat_map(|y| span(r.b[0], r.b[2], pw).map(move |x| (x, y)))
                .filter_map(|(x, y)| pixmap.pixel(x as u32, y as u32))
                .map(|p| {
                    let p = p.demultiply();
                    let back = [p.red(), p.green(), p.blue(), 255];
                    let alpha = (r.color[3] as f32 * r.opacity).round().clamp(0.0, 255.0) as u8;
                    let front = crate::layout::over([r.color[0], r.color[1], r.color[2], alpha], back);
                    crate::layout::contrast(front, back)
                })
                .collect();
            seen.sort_by(f32::total_cmp);
            // The worst tenth, not the worst pixel: an edge of a shape under a letter does not make it unreadable.
            seen.get(seen.len() / 10).copied().unwrap_or(f32::MAX)
        })
        .collect()
}

fn strip(n: &mut Node) {
    n.items.retain(|i| !matches!(i, Item::Text(_)));
    n.children.iter_mut().for_each(strip);
}

fn pairs<T>(v: &[T]) -> impl Iterator<Item = (&T, &T)> {
    v.iter().enumerate().flat_map(move |(i, a)| v[i + 1..].iter().map(move |b| (a, b)))
}

fn pairs_at(n: usize) -> impl Iterator<Item = (usize, usize)> {
    (0..n).flat_map(move |i| (i + 1..n).map(move |j| (i, j)))
}

fn between(d: f32, lo: f32, hi: f32) -> bool {
    d > lo && d < hi
}

fn boxed((x, y, w, h): (f32, f32, f32, f32)) -> [f32; 4] {
    [x, y, x + w, y + h]
}

fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn intersect(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

fn area(b: [f32; 4]) -> f32 {
    (b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0)
}

fn contains(outer: [f32; 4], inner: [f32; 4]) -> bool {
    outer[0] <= inner[0] + 0.5 && outer[1] <= inner[1] + 0.5 && outer[2] >= inner[2] - 0.5 && outer[3] >= inner[3] - 0.5
}

fn same_box(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.5)
}

fn opaque(c: Rgba) -> Rgba {
    [c[0], c[1], c[2], 255]
}

/// The distance of two colours as the eye sees it, CIE 1976.
fn delta_e(a: Rgba, b: Rgba) -> f32 {
    fn lab(c: Rgba) -> [f32; 3] {
        let lin = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        let (r, g, b) = (lin(c[0]), lin(c[1]), lin(c[2]));
        let xyz = [(0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.9505, 0.2126 * r + 0.7152 * g + 0.0722 * b, (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.089];
        let f = |t: f32| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
        let [x, y, z] = xyz.map(f);
        [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
    }
    let (p, q) = (lab(a), lab(b));
    p.iter().zip(q).map(|(x, y)| (x - y).powi(2)).sum::<f32>().sqrt()
}

mod grade;
pub use grade::{grade, Calibration, Grade};

#[cfg(test)]
mod tests;
