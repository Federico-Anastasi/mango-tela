//! The deck read from a .pptx brought to the numbers a person would write: positions, sizes, insets and radii in whole
//! pixels, and the insets PowerPoint gives every text box folded into the box, so the text stays where it was; a group
//! of one shape is that shape; and the text style most of the deck shares is the deck's own.

use super::color::Color;
use super::model::*;

pub fn round(deck: &mut Deck) {
    deck.size = deck.size.round();
    deck.width = deck.width.round();
    deck.height = deck.height.round();
    let shapes = deck.masters.iter_mut().flatten().chain(deck.layouts.iter_mut().flat_map(|l| l.shapes.iter_mut())).chain(deck.slides.iter_mut().flat_map(|s| s.shapes.iter_mut()));
    shapes.for_each(shape);
}

fn shape(sh: &mut Shape) {
    collapse(sh);
    absorb_insets(sh);
    // Both edges are rounded, so a box never grows or shrinks by more than a pixel.
    let (right, bottom) = ((sh.x + sh.w).round(), (sh.y + sh.h).round());
    let (thin_w, thin_h) = (sh.w > 0.05, sh.h > 0.05);
    (sh.x, sh.y) = (sh.x.round(), sh.y.round());
    (sh.w, sh.h) = (right - sh.x, bottom - sh.y);
    // A hairline stays one pixel wide: a box of no width or height is a warning.
    if !matches!(sh.geom, Geom::Line | Geom::Group(_) | Geom::Picture(_) | Geom::Table(_) | Geom::Frame(_)) {
        if thin_w {
            sh.w = sh.w.max(1.0);
        }
        if thin_h {
            sh.h = sh.h.max(1.0);
        }
    }
    sh.rotate = sh.rotate.round();
    if let Some(st) = &mut sh.stroke {
        st.width = st.width.round().max(1.0);
        st.dash = st.dash.map(|(d, g)| (d.round().max(1.0), g.round().max(1.0)));
    }
    if let Some(sd) = &mut sh.shadow {
        (sd.blur, sd.offset) = (sd.blur.round(), sd.offset.round());
    }
    if let Some(t) = &mut sh.text {
        text(t);
    }
    match &mut sh.geom {
        Geom::Round(r) => r.iter_mut().for_each(|v| *v = v.round()),
        Geom::Arc { from, to, thick } => {
            (*from, *to) = (from.round(), to.round());
            *thick = thick.map(f64::round);
        }
        Geom::Picture(p) => p.radius = p.radius.round(),
        Geom::Group(kids) => kids.iter_mut().for_each(shape),
        Geom::Table(t) => {
            t.columns.iter_mut().for_each(|c| *c = c.round());
            for (h, cells) in &mut t.rows {
                *h = h.round();
                for c in cells {
                    c.inset = c.inset.map(f64::round);
                    if let Some(t) = &mut c.text {
                        text(t);
                    }
                    if let Some(b) = &mut c.bottom {
                        b.width = b.width.round().max(1.0);
                    }
                }
            }
        }
        _ => {}
    }
}

fn text(t: &mut Text) {
    t.inset = t.inset.map(f64::round);
    for p in &mut t.paras {
        (p.text_x, p.marker_x, p.before, p.after, p.size) = (p.text_x.round(), p.marker_x.round(), p.before.round(), p.after.round(), p.size.round());
        p.runs.iter_mut().for_each(|r| r.style.size = r.style.size.round().max(1.0));
    }
}

/// A text with nothing drawn around it sits in its box inside the insets; the box becomes that inner area, so no
/// padding has to be written and the text is where it was.
fn absorb_insets(sh: &mut Shape) {
    let bare = matches!(sh.geom, Geom::Rect) && sh.fill.is_none() && sh.stroke.is_none() && sh.shadow.is_none() && sh.rotate.rem_euclid(360.0).abs() <= 0.05;
    let Some(t) = sh.text.as_mut().filter(|_| bare) else { return };
    let [l, top, r, b] = t.inset;
    if sh.w - l - r < 1.0 || sh.h - top - b < 1.0 {
        return;
    }
    sh.x += l;
    sh.y += top;
    sh.w -= l + r;
    sh.h -= top + b;
    t.inset = [0.0; 4];
}

/// A group holding one shape is that shape: put where the group's turn would have taken it, and turned as much.
fn collapse(sh: &mut Shape) {
    let Geom::Group(kids) = &mut sh.geom else { return };
    kids.iter_mut().for_each(collapse);
    let [kid] = kids.as_slice() else { return };
    if sh.flip_h || sh.flip_v || kid.flip_h || kid.flip_v {
        return;
    }
    let mut one = kid.clone();
    let (sin, cos) = sh.rotate.to_radians().sin_cos();
    let (dx, dy) = (kid.x + kid.w / 2.0 - sh.w / 2.0, kid.y + kid.h / 2.0 - sh.h / 2.0);
    let (cx, cy) = (sh.x + sh.w / 2.0 + dx * cos - dy * sin, sh.y + sh.h / 2.0 + dx * sin + dy * cos);
    (one.x, one.y) = (cx - kid.w / 2.0, cy - kid.h / 2.0);
    one.rotate = (sh.rotate + kid.rotate).rem_euclid(360.0);
    one.descr = kid.descr.clone().or_else(|| sh.descr.clone());
    *sh = one;
}

/// The text style most of the deck's words share, which the deck line can say once.
pub struct Defaults {
    pub font: String,
    pub size: f64,
    pub color: Color,
    pub leading: f64,
}

/// The font, size, colour and line height of the most letters on the slides; none for a deck without words.
pub fn defaults(deck: &Deck) -> Option<Defaults> {
    fn tally<T: PartialEq>(votes: &mut Vec<(T, f64)>, value: T, weight: f64) {
        match votes.iter_mut().find(|(v, _)| *v == value) {
            Some((_, w)) => *w += weight,
            None => votes.push((value, weight)),
        }
    }
    fn texts<'d>(shapes: &'d [Shape], out: &mut Vec<&'d Text>) {
        for sh in shapes {
            match &sh.geom {
                Geom::Group(kids) => texts(kids, out),
                Geom::Table(t) => out.extend(t.rows.iter().flat_map(|(_, cells)| cells.iter().filter_map(|c| c.text.as_ref()))),
                _ => out.extend(sh.text.as_ref()),
            }
        }
    }
    fn top<T: Clone>(votes: &[(T, f64)]) -> Option<T> {
        votes.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(v, _)| v.clone())
    }
    let mut all = Vec::new();
    deck.slides.iter().for_each(|s| texts(&s.shapes, &mut all));
    let (mut fonts, mut sizes, mut colors, mut leadings) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for p in all.iter().flat_map(|t| &t.paras) {
        let letters = |text: &str| text.chars().filter(|c| !c.is_whitespace()).count() as f64;
        let weight: f64 = p.runs.iter().map(|r| letters(&r.text)).sum();
        if weight == 0.0 {
            continue;
        }
        tally(&mut leadings, (p.leading * 100.0).round() / 100.0, weight);
        for r in &p.runs {
            let w = letters(&r.text);
            tally(&mut fonts, r.style.font.clone(), w);
            tally(&mut sizes, r.style.size, w);
            tally(&mut colors, r.style.color, w);
        }
    }
    Some(Defaults { font: top(&fonts)?, size: top(&sizes)?, color: top(&colors)?, leading: top(&leadings)? })
}
