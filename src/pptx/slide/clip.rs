//! What a clip cuts. PowerPoint cannot cut what a shape holds to a rounded box, so what the cut changes is made by hand:
//! a picture or a flat rectangle is cut to the box, text and shapes that stand out are left whole with a warning, and
//! when that would look wrong everything the clip holds is written as one picture.

use std::sync::Arc;

use super::{Box4, Slide};
use crate::eval::{Paint, Picture};
use crate::layout::{Corners, Item, Node, Page};

/// What a clip needs.
pub(super) struct Plan {
    /// Pictures or flat rectangles stand out of it: they are cut to it.
    pub(super) cut: bool,
    /// Shapes stand out of it that cannot be cut: everything it holds becomes a picture.
    pub(super) picture: bool,
    /// Text stands out of it: written whole.
    pub(super) text: bool,
}

fn corners((x, y, w, h): Box4) -> [(f32, f32); 4] {
    [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
}

/// Whether a box lies inside a box with these rounded corners.
fn fits((x, y, w, h): Box4, clip: Box4, radius: Corners) -> bool {
    let (cx, cy, cw, ch) = clip;
    if x < cx - 0.5 || y < cy - 0.5 || x + w > cx + cw + 0.5 || y + h > cy + ch + 0.5 {
        return false;
    }
    let r = radius.map(|r| r.max(0.0).min(cw / 2.0).min(ch / 2.0));
    // The point of the box nearest each corner is the one farthest from the middle of that corner's arc.
    let inside = |p: (f32, f32), centre: (f32, f32), r: f32, past: bool| !past || r <= 0.0 || (p.0 - centre.0).hypot(p.1 - centre.1) <= r + 0.5;
    inside((x, y), (cx + r[0], cy + r[0]), r[0], x < cx + r[0] && y < cy + r[0])
        && inside((x + w, y), (cx + cw - r[1], cy + r[1]), r[1], x + w > cx + cw - r[1] && y < cy + r[1])
        && inside((x + w, y + h), (cx + cw - r[2], cy + ch - r[2]), r[2], x + w > cx + cw - r[2] && y + h > cy + ch - r[2])
        && inside((x, y + h), (cx + r[3], cy + ch - r[3]), r[3], x < cx + r[3] && y + h > cy + ch - r[3])
}

/// The smallest box that holds a box turned by `angle` degrees about its middle.
fn turned((x, y, w, h): Box4, angle: f32) -> Box4 {
    let (s, c) = angle.to_radians().sin_cos();
    let (bw, bh) = (w * c.abs() + h * s.abs(), w * s.abs() + h * c.abs());
    (x + w / 2.0 - bw / 2.0, y + h / 2.0 - bh / 2.0, bw, bh)
}

pub(super) fn plan(clip: &Node) -> Plan {
    let mut plan = Plan { cut: false, picture: false, text: false };
    clip.children.iter().for_each(|c| scan(c, None, clip, &mut plan));
    plan
}

/// Looks at what `d` draws, and at what it holds, for what stands out of `clip`; `inherited` is the box that holds a
/// turned element, which is all that is known of where what it holds is.
fn scan(d: &Node, inherited: Option<Box4>, clip: &Node, plan: &mut Plan) {
    let radius = clip.clip.expect("a clip");
    let own = inherited.or(d.rotate.map(|a| turned(d.bounds, a)));
    let outside = |b: Box4| !fits(own.unwrap_or(b), clip.bounds, radius);
    for item in d.items.iter().skip(d.shadow.as_ref().map_or(0, |s| s.layers)) {
        match item {
            Item::Text(t) => plan.text |= outside((t.x, t.baseline - t.size, t.glyphs.last().map_or(0.0, |g| g.x + g.advance - t.x), t.size * 1.25)),
            Item::Rect { x, y, w, h, fill, stroke, .. } if outside((*x, *y, *w, *h)) => {
                if own.is_some() || stroke.is_some() || !matches!(fill, Some(Paint::Solid(_))) {
                    plan.picture = true;
                } else {
                    plan.cut = true;
                }
            }
            Item::Image { bbox, .. } if outside(*bbox) => {
                if own.is_some() {
                    plan.picture = true;
                } else {
                    plan.cut = true;
                }
            }
            Item::Ellipse { x, y, w, h, .. } => plan.picture |= outside((*x, *y, *w, *h)),
            Item::Path { bbox, .. } => plan.picture |= outside(*bbox),
            Item::Rect { .. } | Item::Image { .. } => {}
        }
    }
    if d.clip.is_some() {
        // What a clip inside holds is cut to it: its box is all that can stand out.
        plan.picture |= outside(d.bounds);
        return;
    }
    d.children.iter().for_each(|c| scan(c, own, clip, plan));
}

impl Slide<'_, '_> {
    /// The part of a box that is inside the clips in force, with its corners: those of the box where it keeps its own
    /// corners, those of a clip where it reaches the clip's corner.
    pub(super) fn within_clips(&self, mut b: Box4, mut radii: Corners) -> Option<(Box4, Corners)> {
        let near = |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).abs() < 0.5 && (p.1 - q.1).abs() < 0.5;
        for (clip, clip_radii) in &self.clips {
            let (x0, y0) = (b.0.max(clip.0), b.1.max(clip.1));
            let (x1, y1) = ((b.0 + b.2).min(clip.0 + clip.2), (b.1 + b.3).min(clip.1 + clip.3));
            if x1 <= x0 || y1 <= y0 {
                return None;
            }
            let cut = (x0, y0, x1 - x0, y1 - y0);
            let mut next = [0.0; 4];
            for k in 0..4 {
                let p = corners(cut)[k];
                if near(p, corners(b)[k]) {
                    next[k] = radii[k];
                }
                if near(p, corners(*clip)[k]) {
                    next[k] = next[k].max(clip_radii[k]);
                }
            }
            (b, radii) = (cut, next);
        }
        Some((b, radii))
    }

    /// Everything a clip holds, as a picture of its box: what PowerPoint cannot cut by itself.
    pub(super) fn picture_of(&mut self, n: &Node) -> Result<(), String> {
        let (x, y, w, h) = n.bounds;
        let mut held = n.clone();
        held.items.clear();
        held.shadow = None;
        held.rotate = None;
        held.scale(1.0, (-x, -y));
        let page = Page { width: w, height: h, root: held, notes: Vec::new() };
        let bytes = crate::png::page(&page, self.faces.fonts(), 2.0)?;
        let picture = Picture(Arc::from(bytes));
        self.picture(n, super::Photo { bbox: n.bounds, draw: n.bounds, radius: [0.0; 4], opacity: 1.0, path: "clip", data: &picture }, "")
    }
}
