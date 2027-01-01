//! The outlines of shapes: the common presets as points, and free-form paths with their curves cut into short lines.

use std::collections::HashMap;

use roxmltree::Node;

use super::model::{Geom, Path};

fn poly(points: &[(f64, f64)]) -> Geom {
    Geom::Poly(vec![Path { points: points.to_vec(), closed: true }])
}

/// A circular or elliptical arc as points in the unit box, `from` and `to` in degrees clockwise from 3 o'clock.
fn arc_points(from: f64, sweep: f64) -> Vec<(f64, f64)> {
    let n = ((sweep.abs() / 6.0).ceil() as usize).max(2);
    (0..=n)
        .map(|i| {
            let a = (from + sweep * i as f64 / n as f64).to_radians();
            (0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin())
        })
        .collect()
}

/// Degrees clockwise from 3 o'clock, as DrawingML writes them in 60000ths, to degrees clockwise from the top.
fn from_top(angle: f64) -> f64 {
    (angle / 60_000.0 + 90.0).rem_euclid(360.0)
}

fn scale_to_box(points: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    let (min_x, max_x) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
    let (min_y, max_y) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    points.into_iter().map(|(x, y)| ((x - min_x) / (max_x - min_x), (y - min_y) / (max_y - min_y))).collect()
}

/// A preset shape by name, for a box of `w` by `h` pixels. `adj` holds the shape's adjust values.
/// None when the language has no way to draw it.
pub fn preset(name: &str, adj: &HashMap<String, f64>, w: f64, h: f64) -> Option<Geom> {
    let a = |key: &str, default: f64| adj.get(key).copied().unwrap_or(default) / 100_000.0;
    let ss = w.min(h);
    let across = |px: f64| if w > 0.0 { px / w } else { 0.0 };
    let down = |px: f64| if h > 0.0 { px / h } else { 0.0 };
    Some(match name {
        "rect" | "flowChartProcess" | "flowChartPredefinedProcess" | "flowChartInternalStorage" | "textBox" => Geom::Rect,
        "roundRect" | "flowChartAlternateProcess" => {
            let r = (a("adj", 16667.0).clamp(0.0, 0.5)) * ss;
            Geom::Round([r; 4])
        }
        "flowChartTerminator" => Geom::Round([ss / 2.0; 4]),
        "round2SameRect" => {
            let (top, bottom) = (a("adj1", 16667.0).clamp(0.0, 0.5) * ss, a("adj2", 0.0).clamp(0.0, 0.5) * ss);
            Geom::Round([top, top, bottom, bottom])
        }
        "round2DiagRect" => {
            let (main, other) = (a("adj1", 16667.0).clamp(0.0, 0.5) * ss, a("adj2", 0.0).clamp(0.0, 0.5) * ss);
            Geom::Round([main, other, main, other])
        }
        "round1Rect" => Geom::Round([0.0, a("adj", 16667.0).clamp(0.0, 0.5) * ss, 0.0, 0.0]),
        "ellipse" | "flowChartConnector" => Geom::Ellipse,
        "line" | "straightConnector1" | "curvedConnector2" | "curvedConnector3" | "curvedConnector4" | "curvedConnector5" => Geom::Line,
        "bentConnector2" => Geom::Poly(vec![Path { points: vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)], closed: false }]),
        "bentConnector3" => {
            let m = a("adj1", 50000.0);
            Geom::Poly(vec![Path { points: vec![(0.0, 0.0), (m, 0.0), (m, 1.0), (1.0, 1.0)], closed: false }])
        }
        "triangle" => poly(&[(a("adj", 50000.0), 0.0), (1.0, 1.0), (0.0, 1.0)]),
        "rtTriangle" => poly(&[(0.0, 0.0), (0.0, 1.0), (1.0, 1.0)]),
        "diamond" | "flowChartDecision" => poly(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
        "parallelogram" => {
            let o = across(a("adj", 25000.0) * ss);
            poly(&[(o, 0.0), (1.0, 0.0), (1.0 - o, 1.0), (0.0, 1.0)])
        }
        "trapezoid" => {
            let o = across(a("adj", 25000.0) * ss);
            poly(&[(o, 0.0), (1.0 - o, 0.0), (1.0, 1.0), (0.0, 1.0)])
        }
        "hexagon" => {
            let o = across(a("adj", 25000.0) * ss);
            poly(&[(0.0, 0.5), (o, 0.0), (1.0 - o, 0.0), (1.0, 0.5), (1.0 - o, 1.0), (o, 1.0)])
        }
        "octagon" => {
            let (ox, oy) = (across(a("adj", 29289.0) * ss), down(a("adj", 29289.0) * ss));
            poly(&[(ox, 0.0), (1.0 - ox, 0.0), (1.0, oy), (1.0, 1.0 - oy), (1.0 - ox, 1.0), (ox, 1.0), (0.0, 1.0 - oy), (0.0, oy)])
        }
        "pentagon" => poly(&[(0.5, 0.0), (1.0, 0.382), (0.809, 1.0), (0.191, 1.0), (0.0, 0.382)]),
        "homePlate" => {
            let o = across(a("adj", 50000.0) * ss);
            poly(&[(0.0, 0.0), (1.0 - o, 0.0), (1.0, 0.5), (1.0 - o, 1.0), (0.0, 1.0)])
        }
        "chevron" => {
            let o = across(a("adj", 50000.0) * ss);
            poly(&[(0.0, 0.0), (1.0 - o, 0.0), (1.0, 0.5), (1.0 - o, 1.0), (0.0, 1.0), (o, 0.5)])
        }
        "rightArrow" | "leftArrow" => {
            let (shaft, head) = (a("adj1", 50000.0).clamp(0.0, 1.0), across(a("adj2", 50000.0) * ss).clamp(0.0, 1.0));
            let (lo, hi) = (0.5 - shaft / 2.0, 0.5 + shaft / 2.0);
            let right = [(0.0, lo), (1.0 - head, lo), (1.0 - head, 0.0), (1.0, 0.5), (1.0 - head, 1.0), (1.0 - head, hi), (0.0, hi)];
            if name == "rightArrow" {
                poly(&right)
            } else {
                poly(&right.map(|(x, y)| (1.0 - x, y)))
            }
        }
        "upArrow" | "downArrow" => {
            let (shaft, head) = (a("adj1", 50000.0).clamp(0.0, 1.0), down(a("adj2", 50000.0) * ss).clamp(0.0, 1.0));
            let (lo, hi) = (0.5 - shaft / 2.0, 0.5 + shaft / 2.0);
            let down_arrow = [(lo, 0.0), (hi, 0.0), (hi, 1.0 - head), (1.0, 1.0 - head), (0.5, 1.0), (0.0, 1.0 - head), (lo, 1.0 - head)];
            if name == "downArrow" {
                poly(&down_arrow)
            } else {
                poly(&down_arrow.map(|(x, y)| (x, 1.0 - y)))
            }
        }
        "plus" | "mathPlus" => {
            let (ox, oy) = (across(a("adj", 25000.0) * ss), down(a("adj", 25000.0) * ss));
            poly(&[
                (ox, 0.0),
                (1.0 - ox, 0.0),
                (1.0 - ox, oy),
                (1.0, oy),
                (1.0, 1.0 - oy),
                (1.0 - ox, 1.0 - oy),
                (1.0 - ox, 1.0),
                (ox, 1.0),
                (ox, 1.0 - oy),
                (0.0, 1.0 - oy),
                (0.0, oy),
                (ox, oy),
            ])
        }
        "star5" => {
            let points = (0..10)
                .map(|i| {
                    let r = if i % 2 == 0 { 1.0 } else { 0.382 };
                    let t = (-90.0 + 36.0 * i as f64).to_radians();
                    (r * t.cos(), r * t.sin())
                })
                .collect();
            poly(&scale_to_box(points))
        }
        "donut" => Geom::Arc { from: 0.0, to: 360.0, thick: Some(a("adj", 25000.0) * ss) },
        "pie" | "pieWedge" => {
            let (s, e) = (adj.get("adj1").copied().unwrap_or(0.0), adj.get("adj2").copied().unwrap_or(16_200_000.0));
            Geom::Arc { from: from_top(s), to: from_top(e), thick: None }
        }
        "blockArc" => {
            let (s, e) = (adj.get("adj1").copied().unwrap_or(10_800_000.0), adj.get("adj2").copied().unwrap_or(0.0));
            Geom::Arc { from: from_top(s), to: from_top(e), thick: Some(a("adj3", 25000.0) * ss) }
        }
        "arc" => {
            let (s, e) = (adj.get("adj1").copied().unwrap_or(16_200_000.0) / 60_000.0, adj.get("adj2").copied().unwrap_or(0.0) / 60_000.0);
            let sweep = (e - s).rem_euclid(360.0);
            Geom::Poly(vec![Path { points: arc_points(s, sweep), closed: false }])
        }
        _ => return None,
    })
}

fn point(pt: Node, (pw, ph): (f64, f64)) -> (f64, f64) {
    let n = |k: &str| pt.attribute(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    (n("x") / pw, n("y") / ph)
}

/// The paths of a `a:custGeom`, for a shape of `w` by `h` EMU, each cut into subpaths at its `moveTo`s.
/// `filled` says the shape has a fill, which closes a path that was not closed on purpose.
pub fn custom(geom: Node, w_emu: f64, h_emu: f64, filled: bool) -> Vec<Path> {
    let mut paths = Vec::new();
    let Some(list) = geom.children().find(|c| c.has_tag_name("pathLst")) else { return paths };
    for path in list.children().filter(|c| c.has_tag_name("path")) {
        let dim = |k: &str, fallback: f64| path.attribute(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| *v > 0.0).unwrap_or(fallback);
        let size = (dim("w", w_emu.max(1.0)), dim("h", h_emu.max(1.0)));
        let open_shape = path.attribute("fill") == Some("none") || !filled;
        let first = paths.len();
        let mut current: Vec<(f64, f64)> = Vec::new();
        let mut closed = false;
        let mut finish = |current: &mut Vec<(f64, f64)>, closed: &mut bool| {
            if current.len() >= 2 {
                paths.push(Path { points: std::mem::take(current), closed: *closed || !open_shape });
            }
            current.clear();
            *closed = false;
        };
        for cmd in path.children().filter(Node::is_element) {
            let pts: Vec<(f64, f64)> = cmd.children().filter(|c| c.has_tag_name("pt")).map(|p| point(p, size)).collect();
            match cmd.tag_name().name() {
                "moveTo" => {
                    finish(&mut current, &mut closed);
                    current.extend(pts);
                }
                "lnTo" => current.extend(pts),
                "cubicBezTo" if pts.len() == 3 && !current.is_empty() => {
                    let p0 = *current.last().unwrap();
                    for i in 1..=12 {
                        let t = i as f64 / 12.0;
                        let u = 1.0 - t;
                        let at = |f: fn((f64, f64)) -> f64| u * u * u * f(p0) + 3.0 * u * u * t * f(pts[0]) + 3.0 * u * t * t * f(pts[1]) + t * t * t * f(pts[2]);
                        current.push((at(|p| p.0), at(|p| p.1)));
                    }
                }
                "quadBezTo" if pts.len() == 2 && !current.is_empty() => {
                    let p0 = *current.last().unwrap();
                    for i in 1..=8 {
                        let t = i as f64 / 8.0;
                        let u = 1.0 - t;
                        let at = |f: fn((f64, f64)) -> f64| u * u * f(p0) + 2.0 * u * t * f(pts[0]) + t * t * f(pts[1]);
                        current.push((at(|p| p.0), at(|p| p.1)));
                    }
                }
                "arcTo" if !current.is_empty() => {
                    let n = |k: &str| cmd.attribute(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                    let (wr, hr) = (n("wR") / size.0, n("hR") / size.1);
                    let (start, sweep) = (n("stAng") / 60_000.0, n("swAng") / 60_000.0);
                    let param = |deg: f64| {
                        let a = deg.to_radians();
                        (wr * a.sin()).atan2(hr * a.cos())
                    };
                    let p0 = *current.last().unwrap();
                    let t0 = param(start);
                    let centre = (p0.0 - wr * t0.cos(), p0.1 - hr * t0.sin());
                    let steps = ((sweep.abs() / 6.0).ceil() as usize).max(2);
                    for i in 1..=steps {
                        let t = param(start + sweep * i as f64 / steps as f64);
                        current.push((centre.0 + wr * t.cos(), centre.1 + hr * t.sin()));
                    }
                }
                "close" => closed = true,
                _ => {}
            }
        }
        finish(&mut current, &mut closed);
        if !open_shape {
            let contours = paths.split_off(first);
            paths.extend(cut_holes(contours));
        }
    }
    paths
}

type Contour = Vec<(f64, f64)>;

fn inside(p: (f64, f64), contour: &[(f64, f64)]) -> bool {
    let mut odd = false;
    for (i, a) in contour.iter().enumerate() {
        let b = contour[(i + 1) % contour.len()];
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            odd = !odd;
        }
    }
    odd
}

fn signed_area(contour: &[(f64, f64)]) -> f64 {
    contour.iter().enumerate().map(|(i, a)| a.0 * contour[(i + 1) % contour.len()].1 - contour[(i + 1) % contour.len()].0 * a.1).sum::<f64>() / 2.0
}

/// The contours of one filled path with their holes cut into them. A path fills where an odd number of its contours
/// lie around a point, so a contour inside one is a hole, and one inside that a shape again. The drawing has no
/// holes, so each is joined to the contour around it by a cut of no width, wound the other way round, and the one
/// outline fills the same area.
fn cut_holes(contours: Vec<Path>) -> Vec<Path> {
    if contours.len() < 2 || contours.iter().any(|c| !c.closed) {
        return contours;
    }
    let boxes: Vec<[f64; 4]> = contours
        .iter()
        .map(|c| c.points.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]))
        .collect();
    let areas: Vec<f64> = contours.iter().map(|c| signed_area(&c.points).abs()).collect();
    // For each contour, the smallest one around it and how many there are.
    let around: Vec<(Option<usize>, usize)> = (0..contours.len())
        .map(|i| {
            let (mut smallest, mut count) = (None::<usize>, 0);
            for j in (0..contours.len()).filter(|j| *j != i && areas[*j] > areas[i]) {
                let (a, b) = (&boxes[i], &boxes[j]);
                if b[0] <= a[0] && b[1] <= a[1] && b[2] >= a[2] && b[3] >= a[3] && inside(contours[i].points[0], &contours[j].points) {
                    count += 1;
                    if smallest.is_none_or(|s| areas[j] < areas[s]) {
                        smallest = Some(j);
                    }
                }
            }
            (smallest, count)
        })
        .collect();
    let is_hole = |i: usize| contours[i].points.len() >= 3 && areas[i] > 0.0 && around[i].1 % 2 == 1 && around[i].0.is_some_and(|p| around[p].1.is_multiple_of(2));
    let mut holes: Vec<Vec<Contour>> = vec![Vec::new(); contours.len()];
    let mut out = Vec::new();
    for (i, c) in contours.iter().enumerate() {
        match around[i].0.filter(|_| is_hole(i)) {
            Some(parent) => {
                let mut points = c.points.clone();
                if (signed_area(&points) > 0.0) == (signed_area(&contours[parent].points) > 0.0) {
                    points.reverse();
                }
                holes[parent].push(points);
            }
            None => out.push(i),
        }
    }
    out.into_iter().map(|i| Path { points: join_holes(contours[i].points.clone(), std::mem::take(&mut holes[i])), closed: true }).collect()
}

/// A hole cut into a point of the outline: the hole, the point of it the cut ends at, and the angle of the cut.
struct Cut {
    hole: usize,
    at: usize,
    turn: f64,
}

/// `outline` with each of `holes` joined to it by a cut from the hole's rightmost point to a point of the outline in
/// sight of it: the end of the edge that a ray to the right meets first, or a point in the way, the one that makes
/// the smallest angle with the ray. The holes go from right to left, so the ray never meets one still to be joined.
/// A hole whose ray meets nothing stays filled.
///
/// The edges are looked up by height, since a drawing can have thousands of holes in one outline. The cuts are not
/// edges to look at: a cut that crosses another has no width and changes nothing.
fn join_holes(outline: Contour, mut holes: Vec<Contour>) -> Contour {
    if holes.is_empty() {
        return outline;
    }
    let rightmost = |h: &Contour| h.iter().enumerate().fold(0, |best, (i, p)| if p.0 > h[best].0 { i } else { best });
    holes.sort_by(|a, b| b[rightmost(b)].0.total_cmp(&a[rightmost(a)].0));
    // The outline keeps the winding it started with, and its holes the other one: the interior is on the same side
    // all along.
    let side = signed_area(&outline).signum();
    let mut all = vec![outline];
    all.extend(holes);
    let (low, high) = all.iter().flatten().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    let rows = (all.iter().map(Vec::len).sum::<usize>() / 4).clamp(1, 4096);
    let row = |y: f64| (((y - low) / (high - low).max(f64::MIN_POSITIVE) * rows as f64) as usize).min(rows - 1);
    // Every edge, by the contour and the point it starts at, in each row of heights it crosses.
    let mut grid: Vec<Vec<(usize, usize)>> = vec![Vec::new(); rows];
    for (c, contour) in all.iter().enumerate() {
        for (k, a) in contour.iter().enumerate() {
            let b = contour[(k + 1) % contour.len()];
            (row(a.1.min(b.1))..=row(a.1.max(b.1))).for_each(|r| grid[r].push((c, k)));
        }
    }
    let mut joined = vec![false; all.len()];
    joined[0] = true;
    // The holes cut into each point, with the angle of the cut from the edge leaving the point, widest first.
    let mut cuts: HashMap<(usize, usize), Vec<Cut>> = HashMap::new();
    let cross = |o: (f64, f64), p: (f64, f64), q: (f64, f64)| (p.0 - o.0) * (q.1 - o.1) - (p.1 - o.1) * (q.0 - o.0);
    for h in 1..all.len() {
        let at = rightmost(&all[h]);
        let from = all[h][at];
        let mut hit: Option<(f64, (usize, usize))> = None;
        for &(c, k) in grid[row(from.1)].iter().filter(|(c, _)| joined[*c]) {
            let (a, b) = (all[c][k], all[c][(k + 1) % all[c].len()]);
            if (a.1 <= from.1) == (b.1 <= from.1) {
                continue;
            }
            let x = a.0 + (from.1 - a.1) * (b.0 - a.0) / (b.1 - a.1);
            if x >= from.0 && hit.is_none_or(|(best, _)| x < best) {
                hit = Some((x, if a.0 > b.0 { (c, k) } else { (c, (k + 1) % all[c].len()) }));
            }
        }
        let Some((x, end)) = hit else { continue };
        let (meet, corner) = ((x, from.1), all[end.0][end.1]);
        let in_triangle = |q: (f64, f64)| {
            let (d1, d2, d3) = (cross(from, meet, q), cross(meet, corner, q), cross(corner, from, q));
            d1 != 0.0 && d2 != 0.0 && d3 != 0.0 && (d1 < 0.0) == (d2 < 0.0) && (d2 < 0.0) == (d3 < 0.0)
        };
        let angle = |q: (f64, f64)| (q.1 - from.1).abs().atan2(q.0 - from.0);
        let mut best = end;
        for &(c, k) in grid[row(from.1.min(corner.1))..=row(from.1.max(corner.1))].iter().flatten().filter(|(c, _)| joined[*c]) {
            let q = all[c][k];
            if q != corner && in_triangle(q) && angle(q) < angle(all[best.0][best.1]) {
                best = (c, k);
            }
        }
        let (p, next) = (all[best.0][best.1], all[best.0][(best.1 + 1) % all[best.0].len()]);
        let (leaving, towards) = ((next.0 - p.0, next.1 - p.1), (from.0 - p.0, from.1 - p.1));
        let turn = (side * (leaving.0 * towards.1 - leaving.1 * towards.0)).atan2(leaving.0 * towards.0 + leaving.1 * towards.1).rem_euclid(std::f64::consts::TAU);
        let here = cuts.entry(best).or_default();
        here.push(Cut { hole: h, at, turn });
        here.sort_by(|a, b| b.turn.total_cmp(&a.turn));
        joined[h] = true;
    }
    // Walk the outline; at a point with cuts, go round each hole from its end of the cut and come back.
    struct Walk {
        contour: usize,
        start: usize,
        step: usize,
        cut: usize,
        placed: bool,
    }
    let mut out = Vec::with_capacity(all.iter().map(Vec::len).sum::<usize>() + 2 * cuts.len());
    let mut stack = vec![Walk { contour: 0, start: 0, step: 0, cut: 0, placed: false }];
    while let Some(w) = stack.last_mut() {
        let len = all[w.contour].len();
        if w.step == len {
            if w.contour != 0 {
                out.push(all[w.contour][w.start]);
            }
            stack.pop();
            if let Some(parent) = stack.last() {
                out.push(all[parent.contour][(parent.start + parent.step) % all[parent.contour].len()]);
            }
            continue;
        }
        let k = (w.start + w.step) % len;
        if !w.placed {
            out.push(all[w.contour][k]);
            w.placed = true;
        }
        match cuts.get(&(w.contour, k)).and_then(|here| here.get(w.cut)) {
            Some(cut) => {
                w.cut += 1;
                stack.push(Walk { contour: cut.hole, start: cut.at, step: 0, cut: 0, placed: false });
            }
            None => {
                w.step += 1;
                w.cut = 0;
                w.placed = false;
            }
        }
    }
    out
}

/// Whether a free-form outline is close to an ellipse: it nearly touches its box on all four sides, and each of its points
/// is within 5% of the radius from the ellipse through its extremes.
pub fn roughly_ellipse(paths: &[Path]) -> bool {
    let [path] = paths else { return false };
    if !path.closed || path.points.len() < 8 {
        return false;
    }
    let pts = &path.points;
    let (lo_x, hi_x) = pts.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
    let (lo_y, hi_y) = pts.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    if lo_x > 0.06 || lo_y > 0.06 || hi_x < 0.94 || hi_y < 0.94 {
        return false;
    }
    let (cx, cy, a, b) = ((lo_x + hi_x) / 2.0, (lo_y + hi_y) / 2.0, (hi_x - lo_x) / 2.0, (hi_y - lo_y) / 2.0);
    pts.iter().all(|(x, y)| (((x - cx) / a).hypot((y - cy) / b) - 1.0).abs() <= 0.05)
}

/// A free-form outline that is a rectangle, a rectangle with rounded corners or an ellipse filling its box of `w` by
/// `h` pixels, as that shape: every point on it within three quarters of a pixel, and as much area inside.
pub fn boxy(paths: &[Path], w: f64, h: f64) -> Option<Geom> {
    let [path] = paths else { return None };
    if !path.closed || path.points.len() < 4 || w < 1.0 || h < 1.0 {
        return None;
    }
    let pts: Vec<(f64, f64)> = path.points.iter().map(|(x, y)| (x * w, y * h)).collect();
    let near = 0.75;
    let area = pts.iter().zip(pts.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>().abs() / 2.0;
    let (lo_x, hi_x) = pts.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
    let (lo_y, hi_y) = pts.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
    if lo_x.abs() > near || lo_y.abs() > near || (hi_x - w).abs() > near || (hi_y - h).abs() > near {
        return None;
    }
    let same_area = |want: f64| (area - want).abs() <= (w + h) * near;
    let (a, b) = (w / 2.0, h / 2.0);
    // A stadium has straight sides, so it is not on the ellipse; a circle is one, not a box with round corners.
    let on_ellipse = pts.iter().all(|(x, y)| {
        let (dx, dy) = (x - a, y - b);
        let r = (dx * dx / (a * a) + dy * dy / (b * b)).sqrt();
        (r - 1.0).abs() * a.min(b) <= near
    });
    if on_ellipse && same_area(std::f64::consts::PI * a * b) {
        return Some(Geom::Ellipse);
    }
    // Each corner's radius from the point of the outline nearest to it, which a round corner keeps r(√2 − 1) away;
    // top left, top right, bottom right, bottom left.
    // Then every point of the curve, u and v from the two sides, gives one: (u − r)² + (v − r)² = r².
    let radius = |(cx, cy): (f64, f64)| {
        let first = pts.iter().map(|(x, y)| (x - cx).hypot(y - cy)).fold(f64::MAX, f64::min) / (2f64.sqrt() - 1.0);
        let on_curve: Vec<f64> = pts
            .iter()
            .map(|(x, y)| ((x - cx).abs(), (y - cy).abs()))
            .filter(|(u, v)| *u > near && *v > near && *u < first + near && *v < first + near)
            .map(|(u, v)| u + v + (2.0 * u * v).sqrt())
            .collect();
        if on_curve.is_empty() { first } else { on_curve.iter().sum::<f64>() / on_curve.len() as f64 }
    };
    let r = [radius((0.0, 0.0)), radius((w, 0.0)), radius((w, h)), radius((0.0, h))];
    if r.iter().any(|v| *v > a.min(b) + near) {
        return None;
    }
    // Distance from the outline of the box with those corners, by the quarter each point is in.
    let off = |(x, y): (f64, f64)| {
        let k = match (x < a, y < b) {
            (true, true) => r[0],
            (false, true) => r[1],
            (false, false) => r[2],
            (true, false) => r[3],
        };
        let (qx, qy) = ((x - a).abs() - (a - k), (y - b).abs() - (b - k));
        (qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - k).abs()
    };
    let corners: f64 = r.iter().map(|k| (4.0 - std::f64::consts::PI) * k * k / 4.0).sum();
    if !pts.iter().all(|p| off(*p) <= near) || !same_area(w * h - corners) {
        return None;
    }
    Some(if r.iter().all(|k| *k <= near) {
        Geom::Rect
    } else if r.iter().all(|k| (k - r[0]).abs() <= 1.0) {
        Geom::Round([(r.iter().sum::<f64>() / 4.0 * 100.0).round() / 100.0; 4])
    } else {
        Geom::Round(r.map(|k| (k * 100.0).round() / 100.0))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rounded_rectangle_takes_its_radius_from_the_shorter_side() {
        let adj = HashMap::from([("adj".to_string(), 50_000.0)]);
        assert_eq!(preset("roundRect", &adj, 200.0, 100.0), Some(Geom::Round([50.0; 4])));
    }

    fn parsed(xml: &str, w: f64, h: f64) -> Vec<Path> {
        let doc = roxmltree::Document::parse(xml).unwrap();
        custom(doc.root_element(), w, h, true)
    }

    #[test]
    fn a_free_form_outline_that_is_a_box_becomes_one() {
        // A 400 by 200 box with corners of 20, drawn as PowerPoint writes it: straight sides and quarter arcs.
        let arc = |x: u32, y: u32, st: i64| format!(r#"<lnTo><pt x="{x}" y="{y}"/></lnTo><arcTo wR="20" hR="20" stAng="{}" swAng="5400000"/>"#, st * 60_000);
        let round = format!(
            r#"<custGeom xmlns="a"><pathLst><path w="400" h="200"><moveTo><pt x="20" y="0"/></moveTo>{}{}{}{}<close/></path></pathLst></custGeom>"#,
            arc(380, 0, 270),
            arc(400, 180, 0),
            arc(20, 200, 90),
            arc(0, 20, 180)
        );
        assert_eq!(boxy(&parsed(&round, 400.0, 200.0), 400.0, 200.0), Some(Geom::Round([20.0; 4])));
        let square = r#"<custGeom xmlns="a"><pathLst><path w="10" h="10"><moveTo><pt x="0" y="0"/></moveTo><lnTo><pt x="10" y="0"/></lnTo><lnTo><pt x="10" y="10"/></lnTo><lnTo><pt x="0" y="10"/></lnTo><close/></path></pathLst></custGeom>"#;
        assert_eq!(boxy(&parsed(square, 300.0, 100.0), 300.0, 100.0), Some(Geom::Rect));
        let oval = r#"<custGeom xmlns="a"><pathLst><path w="300" h="100"><moveTo><pt x="300" y="50"/></moveTo><arcTo wR="150" hR="50" stAng="0" swAng="21600000"/><close/></path></pathLst></custGeom>"#;
        assert_eq!(boxy(&parsed(oval, 300.0, 100.0), 300.0, 100.0), Some(Geom::Ellipse));
        let triangle = r#"<custGeom xmlns="a"><pathLst><path w="10" h="10"><moveTo><pt x="0" y="10"/></moveTo><lnTo><pt x="5" y="0"/></lnTo><lnTo><pt x="10" y="10"/></lnTo><close/></path></pathLst></custGeom>"#;
        assert_eq!(boxy(&parsed(triangle, 100.0, 100.0), 100.0, 100.0), None);
        // Only the top and the right side: not a box, though every point is on one.
        let corner = r#"<custGeom xmlns="a"><pathLst><path w="10" h="10" fill="none"><moveTo><pt x="0" y="0"/></moveTo><lnTo><pt x="10" y="0"/></lnTo><lnTo><pt x="10" y="10"/></lnTo></path></pathLst></custGeom>"#;
        assert_eq!(boxy(&parsed(corner, 100.0, 100.0), 100.0, 100.0), None);
    }

    #[test]
    fn a_free_form_path_is_cut_at_each_move() {
        let xml = r#"<custGeom xmlns="a"><pathLst><path w="100" h="100"><moveTo><pt x="0" y="0"/></moveTo><lnTo><pt x="100" y="0"/></lnTo><lnTo><pt x="100" y="100"/></lnTo><close/><moveTo><pt x="10" y="10"/></moveTo><lnTo><pt x="20" y="20"/></lnTo></path></pathLst></custGeom>"#;
        let doc = roxmltree::Document::parse(xml).unwrap();
        let paths = custom(doc.root_element(), 100.0, 100.0, true);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0].points, vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]);
        assert!(paths[0].closed);
    }
}
