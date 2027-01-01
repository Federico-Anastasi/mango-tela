//! Rows and columns found in shapes placed by position: which shape holds which, the bands of empty room between the
//! others, and the gaps, margins and alignments that put each one back where it was.

/// How far apart two edges may be and still count as lined up, in an exact copy.
pub const TOL: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    fn area(&self) -> f64 {
        self.w.max(0.0) * self.h.max(0.0)
    }

    /// How far the two overlap across and down; zero or less where they do not.
    fn overlap(&self, o: &Rect) -> (f64, f64) {
        (self.right().min(o.right()) - self.x.max(o.x), self.bottom().min(o.bottom()) - self.y.max(o.y))
    }

    fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect { x, y, w: self.right().max(o.right()) - x, h: self.bottom().max(o.bottom()) - y }
    }

    /// Start and end along a direction: down the page, or across it.
    fn span(&self, down: bool) -> (f64, f64) {
        if down { (self.y, self.bottom()) } else { (self.x, self.right()) }
    }
}

/// How much of an item must lie on a box for the box to hold it, for a text and for any other item.
#[derive(Clone, Copy)]
pub struct Holding {
    pub text: f64,
    pub shape: f64,
}

impl Holding {
    pub const EXACT: Holding = Holding { text: 0.75, shape: 0.98 };
}

pub struct Item {
    pub rect: Rect,
    /// A box others can sit on: a filled or outlined shape or a picture, not a text or a rule.
    pub holds: bool,
    /// A text, whose box often runs past its words: it sits on a box when most of its box does.
    pub text: bool,
}

/// Where children sit across a row or a column, or along the slide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cross {
    Start,
    Center,
    End,
}

pub struct Kid {
    pub node: Node,
    pub rect: Rect,
    /// Its own side across, where its line has none for all its children.
    pub place: Cross,
    /// Distance from that side, kept by a wrapper.
    pub offset: f64,
}

pub enum Node {
    Item(usize),
    /// Two texts whose boxes run a little into each other, one after the other down (or across) a stack of `size`:
    /// the first at its start, the second at its end, both on the side `cross` says.
    Pair { first: usize, second: usize, down: bool, size: f64, cross: Cross },
    /// An item with others laid out on it, in its box.
    Holder(usize, Area),
    Line(Line),
}

pub struct Line {
    pub down: bool,
    pub gap: f64,
    pub cross: Cross,
    /// Its size across, written where its children sit at both sides of it and none of them spans it.
    pub size: Option<f64>,
    pub kids: Vec<Kid>,
    /// Items left where they were, each before the child of this index, at its place from `origin`.
    pub free: Vec<Free>,
    /// A column of rows (or a row of columns) of boxes alike, written as a grid.
    pub grid: Option<Grid>,
    /// Where the children's side across begins on the page.
    start: f64,
}

/// Boxes in columns and rows, filled along the rows.
#[derive(Clone, Copy)]
pub struct Grid {
    pub columns: usize,
    /// The gap between the rows, then between the columns.
    pub gaps: (f64, f64),
    /// Its width, as wide as its boxes and the gaps between them, or it would be as wide as the room it is in.
    pub width: f64,
}

pub struct Free {
    pub item: usize,
    pub before: usize,
    /// The top left corner of the line it is written in.
    pub origin: (f64, f64),
}

/// What fills a box of fixed size, a slide or a holder: a column with its margins, where it sits down the box, and
/// how its children sit across it.
pub struct Area {
    /// Top and bottom, left and right.
    pub pad: (f64, f64),
    pub main: Cross,
    pub line: Line,
}

pub struct Plan {
    pub area: Option<Area>,
    /// The items left where they were, written with `at`.
    pub free: Vec<usize>,
}

/// The flow for `items` on a page, leaving those marked in `free` (and those that cannot be in a flow) where they are.
/// A free item is written in the line where it comes in the order of drawing, unless it is `pinned` to the slide.
pub fn arrange(items: &[Item], page: Rect, free: &[bool], pinned: &[bool], tol: f64, holding: Holding, tidy: bool) -> Plan {
    let mut free = free.to_vec();
    for (i, it) in items.iter().enumerate() {
        let r = it.rect;
        let outside = r.x < page.x - 0.5 || r.y < page.y - 0.5 || r.right() > page.right() + 0.5 || r.bottom() > page.bottom() + 0.5;
        let backdrop = r.w >= page.w * 0.95 && r.h >= page.h * 0.95;
        if outside || backdrop || r.w < 0.0 || r.h < 0.0 || pinned[i] {
            free[i] = true;
        }
    }
    loop {
        match (Arranger { items, free: &free, pinned, tol, holding, tidy }).plan(page) {
            Ok(plan) => return plan,
            Err(k) => free[k] = true,
        }
    }
}

struct Arranger<'a> {
    items: &'a [Item],
    free: &'a [bool],
    pinned: &'a [bool],
    tol: f64,
    holding: Holding,
    /// Whether free items hang from the box they lie in, and what is only decoration leaves the flow before a text.
    tidy: bool,
}

/// An attempt fails with the item to leave out of the flow before the next one.
type Tried<T> = Result<T, usize>;

impl Arranger<'_> {
    fn rect(&self, i: usize) -> Rect {
        self.items[i].rect
    }

    fn plan(&self, page: Rect) -> Tried<Plan> {
        let flow: Vec<usize> = (0..self.items.len()).filter(|i| !self.free[*i]).collect();
        // Each item sits on the smallest box under it that holds all of it.
        let parent: Vec<Option<usize>> = (0..self.items.len())
            .map(|i| {
                if self.free[i] {
                    return None;
                }
                let r = self.rect(i);
                flow.iter()
                    .copied()
                    .filter(|&j| j < i && self.items[j].holds && self.rect(j).area() >= r.area())
                    .filter(|&j| {
                        let (ox, oy) = r.overlap(&self.rect(j));
                        let share = if self.items[i].text { self.holding.text } else { self.holding.shape };
                        r.area() > 0.0 && ox.max(0.0) * oy.max(0.0) >= share * r.area()
                    })
                    .min_by(|a, b| self.rect(*a).area().total_cmp(&self.rect(*b).area()))
            })
            .collect();
        let kids = |of: Option<usize>| -> Vec<usize> { flow.iter().copied().filter(|&i| parent[i] == of).collect() };
        // Siblings that overlap cannot both be in the flow: the one in most overlaps leaves it; between equals, one
        // that holds nothing before one that holds others, then the smaller, so a box keeps what sits on it.
        for of in std::iter::once(None).chain(flow.iter().map(|i| Some(*i))) {
            let set = kids(of);
            let count = |i: usize| set.iter().filter(|&&j| j != i && self.overlaps(i, j)).count();
            let holding = |i: usize| parent.iter().filter(|p| **p == Some(i)).count();
            // A tidy slide keeps its texts in the flow: a shape that is not a text and holds nothing goes first.
            let decor = |i: usize| self.tidy && !self.items[i].text && holding(i) == 0;
            if let Some(worst) = set.iter().copied().filter(|&i| count(i) > 0).max_by(|a, b| {
                decor(*a).cmp(&decor(*b)).then(count(*a).cmp(&count(*b))).then(holding(*b).cmp(&holding(*a))).then(self.rect(*b).area().total_cmp(&self.rect(*a).area()))
            }) {
                return Err(worst);
            }
        }
        let roots = kids(None);
        let free: Vec<usize> = (0..self.items.len()).filter(|i| self.free[*i]).collect();
        let Some(mut area) = (if roots.is_empty() { None } else { Some(self.area(&roots, page, &kids)?) }) else { return Ok(Plan { area: None, free }) };
        if self.tidy {
            self.hang_free(&mut area, &free, page)?;
        } else {
            self.place_free(&mut area, &free, page)?;
        }
        Ok(Plan { area: Some(area), free })
    }

    /// Each free item goes right after the last item drawn under it that it overlaps, so it is drawn over that one
    /// and under those that come later; an item it overlaps that comes earlier and is drawn over it leaves the flow.
    fn place_free(&self, area: &mut Area, free: &[usize], page: Rect) -> Tried<()> {
        let mut order = Vec::new();
        held_line(&area.line, &mut order);
        let pos = |g: usize| order.iter().position(|&o| o == g);
        // The position in `order` each free item comes before, so free items overlapping one another keep their order.
        let mut slots: Vec<(usize, usize)> = Vec::new();
        for &f in free {
            let near = |g: usize| self.overlaps(f, g);
            let under = order.iter().copied().filter(|&g| g < f && near(g)).filter_map(pos).max().map_or(0, |p| p + 1);
            let below = slots.iter().filter(|(g, _)| near(*g)).map(|(_, p)| *p).max().unwrap_or(0);
            let mut slot = under.max(below);
            if self.pinned[f] {
                // On the slide itself: after the whole child of the slide that holds the item before it.
                let tops: Vec<usize> = area.line.kids.iter().map(|k| {
                    let mut v = Vec::new();
                    held(&k.node, &mut v);
                    v.len()
                }).collect();
                let mut end = 0;
                for n in tops {
                    if end >= slot || slot == 0 {
                        break;
                    }
                    end += n;
                }
                slot = end;
            }
            if let Some(&g) = order[..slot].iter().find(|&&g| g > f && near(g)) {
                return Err(g);
            }
            slots.push((f, slot));
        }
        for (f, slot) in slots {
            let at = |line: &mut Line, before: usize, origin| line.free.push(Free { item: f, before, origin });
            if slot == 0 {
                at(&mut area.line, 0, (page.x, page.y));
                continue;
            }
            let after = order[slot - 1];
            if self.pinned[f] {
                let mut count = 0;
                let before = area.line.kids.iter().take_while(|k| {
                    let mut v = Vec::new();
                    held(&k.node, &mut v);
                    let fits = count < slot;
                    count += v.len();
                    fits
                }).count();
                at(&mut area.line, before, (page.x, page.y));
                continue;
            }
            insert_after(&mut area.line, (page.x, page.y), after, f);
        }
        Ok(())
    }

    /// The free items of a tidy slide, each hanging from the smallest box that holds it, or from the slide, at the place
    /// in it where the order of drawing is kept: after the last item under it that it overlaps. Where a box would draw
    /// it over what should be over it, or under what should be under it, the box around that one is tried, then the
    /// boxes it lies mostly on, and at the slide what should be over it and comes before leaves the flow.
    fn hang_free(&self, area: &mut Area, free: &[usize], page: Rect) -> Tried<()> {
        let mut holders = Vec::new();
        holders_of(&area.line, &mut Vec::new(), &mut holders);
        for &f in free {
            let r = self.rect(f);
            let share = |h: &usize| {
                let (ox, oy) = r.overlap(&self.rect(*h));
                ox.max(0.0) * oy.max(0.0) / r.area().max(f64::MIN_POSITIVE)
            };
            let near = |lo: f64, hi: f64| {
                let mut homes: Vec<&(usize, Vec<usize>)> = holders.iter().filter(|(h, _)| !self.pinned[f] && r.area() > 0.0 && (lo..hi).contains(&share(h))).collect();
                homes.sort_by(|a, b| self.rect(a.0).area().total_cmp(&self.rect(b.0).area()));
                homes.into_iter().map(Some)
            };
            let tries: Vec<Option<&(usize, Vec<usize>)>> = near(0.9, 1.1).chain([None]).chain(near(0.5, 0.9)).collect();
            let mut kept = false;
            for home in tries {
                if self.place_at(area, f, home, page).is_empty() {
                    kept = true;
                    break;
                }
                let path = home.map_or(&[][..], |(_, path)| path.as_slice());
                line_at(&mut area.line, path).free.pop();
            }
            if !kept && let Some(g) = self.place_at(area, f, None, page).into_iter().find(|&g| g > f && !self.free[g]) {
                return Err(g);
            }
        }
        Ok(())
    }

    /// Hangs `f` from the box `home` or from the slide, and says which items overlapping it are drawn on the wrong side.
    fn place_at(&self, area: &mut Area, f: usize, home: Option<&(usize, Vec<usize>)>, page: Rect) -> Vec<usize> {
        let (path, origin) = match home {
            Some((h, path)) => (path.as_slice(), (self.rect(*h).x, self.rect(*h).y)),
            None => (&[][..], (page.x, page.y)),
        };
        let under = |g: usize| g < f && self.overlaps(f, g);
        let line = line_at(&mut area.line, path);
        let mut before = line.free.iter().filter(|fr| under(fr.item)).map(|fr| fr.before).max().unwrap_or(0);
        for (k, kid) in line.kids.iter().enumerate() {
            let mut v = Vec::new();
            emitted(&kid.node, &mut v);
            if v.iter().any(|&g| under(g)) {
                before = before.max(k + 1);
            }
        }
        line.free.push(Free { item: f, before, origin });
        let mut order = Vec::new();
        emitted_line(&area.line, &mut order);
        let at = order.iter().position(|&g| g == f).unwrap_or(0);
        order.iter().enumerate().filter(|&(p, &g)| g != f && self.overlaps(f, g) && ((g < f) == (p > at))).map(|(_, &g)| g).collect()
    }

    fn overlaps(&self, a: usize, b: usize) -> bool {
        let (ox, oy) = self.rect(a).overlap(&self.rect(b));
        let (sx, sy) = self.slack(a, b);
        ox > sx && oy > sy
    }

    /// How far two items may run into each other across and down and still follow one another: the boxes of two
    /// texts often do, by their line height, while their words do not; the two are then a pair in a stack.
    fn slack(&self, a: usize, b: usize) -> (f64, f64) {
        if !(self.items[a].text && self.items[b].text) {
            return (0.5, 0.5);
        }
        let (ra, rb) = (self.rect(a), self.rect(b));
        (0.3 * ra.w.min(rb.w), 0.3 * ra.h.min(rb.h))
    }

    fn node(&self, i: usize, kids: &dyn Fn(Option<usize>) -> Vec<usize>) -> Tried<Node> {
        let on = kids(Some(i));
        if on.is_empty() {
            return Ok(Node::Item(i));
        }
        Ok(Node::Holder(i, self.area(&on, self.rect(i), kids)?))
    }

    /// The items `set` in the box `bx`: the margins that fit them in it, then the column they make. What sits in the
    /// middle of the box is centred in it rather than kept there by margins.
    fn area(&self, set: &[usize], bx: Rect, kids: &dyn Fn(Option<usize>) -> Vec<usize>) -> Tried<Area> {
        let (node, u) = self.cut(set, kids)?;
        let (left, right, top, bottom) = (u.x - bx.x, bx.right() - u.right(), u.y - bx.y, bx.bottom() - u.bottom());
        // A text may run past the box it sits on: it is kept from the side it does not run past.
        let (main, pad_y) = if (top - bottom).abs() <= self.tol {
            (Cross::Center, 0.0)
        } else if top >= -(self.tol - TOL) && (top < bottom || bottom < 0.0) {
            (Cross::Start, top.max(0.0))
        } else {
            (Cross::End, bottom.max(0.0))
        };
        let mut line = match node {
            Node::Line(l) if l.down => l,
            other => Line { down: true, gap: 0.0, cross: Cross::Start, size: None, kids: vec![Kid { node: other, rect: u, place: Cross::Start, offset: 0.0 }], free: Vec::new(), grid: None, start: u.x },
        };
        let middle = (bx.x + bx.right()) / 2.0;
        let centred = spans(&line).iter().all(|s| ((s.0 + s.1) / 2.0 - middle).abs() <= self.tol);
        // The smaller margin on each side otherwise, so what is inside always fits and nothing is squeezed.
        let pad_x = if centred { 0.0 } else { left.min(right).max(0.0) };
        settle(&mut line, Some((bx.x + pad_x, bx.right() - pad_x)), self.tol);
        Ok(Area { pad: (pad_y, pad_x), main, line })
    }

    /// The items split where the room between them is widest, down the box or across it, whichever is wider; each
    /// part is split again the same way, so cards side by side under a title are a column of the title and a row of
    /// cards, each card a column. One item is itself.
    fn cut(&self, set: &[usize], kids: &dyn Fn(Option<usize>) -> Vec<usize>) -> Tried<(Node, Rect)> {
        if let [i] = set {
            return Ok((self.node(*i, kids)?, self.rect(*i)));
        }
        if let [a, b] = set
            && let Some(pair) = self.pair(*a, *b)?
        {
            return Ok(pair);
        }
        let span = |band: &[usize], down: bool| band.iter().map(|&i| self.rect(i).span(down)).fold((f64::MAX, f64::MIN), |(s, e), (a, b)| (s.min(a), e.max(b)));
        let mut stray = None;
        let ways = [true, false].map(|down| {
            let mut bands = self.bands(set, down);
            // Two texts that run into each other make one band, a pair; anything else running into its neighbour
            // cannot follow it.
            let mut k = 0;
            let mut paired = vec![false; bands.len()];
            while k + 1 < bands.len() {
                if span(&bands[k + 1], down).0 - span(&bands[k], down).1 >= -0.5 {
                    k += 1;
                    continue;
                }
                if bands[k].len() == 1 && bands[k + 1].len() == 1 && !paired[k] {
                    let next = bands.remove(k + 1);
                    paired.remove(k + 1);
                    bands[k].extend(next);
                    paired[k] = true;
                } else {
                    stray = stray.or(Some(bands[k + 1][0]));
                    return (down, Vec::new(), Vec::new());
                }
            }
            let spans: Vec<(f64, f64)> = bands.iter().map(|b| span(b, down)).collect();
            let gaps: Vec<f64> = spans.windows(2).map(|w| (w[1].0 - w[0].1).max(0.0)).collect();
            (down, bands, gaps)
        });
        let widest = |gaps: &[f64]| gaps.iter().copied().fold(f64::MIN, f64::max);
        let Some((down, bands, gaps)) = ways.into_iter().filter(|(_, b, _)| b.len() >= 2).max_by(|a, b| widest(&a.2).total_cmp(&widest(&b.2)).then(a.0.cmp(&b.0))) else {
            // No band of empty room either way, as in a pinwheel: the smallest leaves the flow.
            return Err(stray.unwrap_or_else(|| *set.iter().min_by(|a, b| self.rect(**a).area().total_cmp(&self.rect(**b).area())).unwrap_or(&set[0])));
        };
        let most = widest(&gaps);
        let near: Vec<usize> = (0..gaps.len()).filter(|&k| gaps[k] >= most - self.tol).collect();
        let mean = near.iter().map(|&k| gaps[k]).sum::<f64>() / near.len() as f64;
        // The same gap everywhere must not move a part by more than the tolerance; else only the widest split.
        let mut drift = 0.0f64;
        let fits = near.iter().all(|&k| {
            drift += mean - gaps[k];
            drift.abs() <= self.tol
        });
        let (at, gap): (Vec<usize>, f64) = if fits { (near, mean) } else { ((0..gaps.len()).filter(|&k| gaps[k] >= most - 0.01).collect(), most) };
        let mut kids_out = Vec::new();
        let mut start = 0;
        for end in at.iter().map(|k| k + 1).chain([bands.len()]) {
            let part: Vec<usize> = bands[start..end].iter().flatten().copied().collect();
            let (node, rect) = self.cut(&part, kids)?;
            kids_out.push(Kid { node, rect, place: Cross::Start, offset: 0.0 });
            start = end;
        }
        let rect = kids_out.iter().skip(1).fold(kids_out[0].rect, |u, k| u.union(&k.rect));
        Ok((Node::Line(Line { down, gap, cross: Cross::Start, size: None, kids: kids_out, free: Vec::new(), grid: None, start: 0.0 }), rect))
    }

    /// Two texts whose boxes run a little into each other, as a pair in a stack, when their sides across line up;
    /// none when they do not run into each other.
    fn pair(&self, a: usize, b: usize) -> Tried<Option<(Node, Rect)>> {
        let (ra, rb) = (self.rect(a), self.rect(b));
        let (ox, oy) = ra.overlap(&rb);
        if !(self.items[a].text && self.items[b].text) || ox <= 0.5 || oy <= 0.5 || self.overlaps(a, b) {
            return Ok(None);
        }
        let (sx, sy) = self.slack(a, b);
        let down = oy <= sy || ox > sx;
        let (first, second) = if ra.span(down).0 <= rb.span(down).0 { (a, b) } else { (b, a) };
        let (f, s) = (self.rect(first).span(!down), self.rect(second).span(!down));
        let cross = if (f.0 - s.0).abs() <= self.tol {
            Cross::Start
        } else if ((f.0 + f.1) / 2.0 - (s.0 + s.1) / 2.0).abs() <= self.tol {
            Cross::Center
        } else if (f.1 - s.1).abs() <= self.tol {
            Cross::End
        } else {
            return Err(second);
        };
        let rect = ra.union(&rb);
        let size = if down { rect.h } else { rect.w };
        Ok(Some((Node::Pair { first, second, down, size, cross }, rect)))
    }

    fn bands(&self, set: &[usize], down: bool) -> Vec<Vec<usize>> {
        let mut sorted = set.to_vec();
        sorted.sort_by(|a, b| self.rect(*a).span(down).0.total_cmp(&self.rect(*b).span(down).0));
        // Each band with how far it reaches and which item reaches that far.
        let mut bands: Vec<(f64, usize, Vec<usize>)> = Vec::new();
        for i in sorted {
            let (start, end) = self.rect(i).span(down);
            match bands.last_mut() {
                Some((reach, by, band)) if start < *reach - if down { self.slack(i, *by).1 } else { self.slack(i, *by).0 } => {
                    band.push(i);
                    if end > *reach {
                        (*reach, *by) = (end, i);
                    }
                }
                _ => bands.push((end, i, vec![i])),
            }
        }
        bands.into_iter().map(|(_, _, b)| b).collect()
    }
}

/// The boxes of a line that are the same thing (the same shapes inside, laid out the same way) are written with the same
/// numbers: the paddings, gaps, distances from an edge and sizes they have in common, where they are `tol` apart or
/// less, become their mean. Then columns of rows of boxes alike become grids. `sizes` holds the width and height of each
/// item, as they will be written; `unit` is the page's width over 1920.
pub fn equalize(plan: &mut Plan, items: &[Item], sizes: &mut [(f64, f64)], tol: f64, unit: f64) {
    let Some(area) = &mut plan.area else { return };
    alike(&mut area.line, items, sizes, tol, unit);
    grids(&mut area.line, items, sizes);
}

/// The mean of each run of values within `tol` of the first of the run, whole.
fn means(values: &[f64], tol: f64) -> Vec<f64> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|a, b| values[*a].total_cmp(&values[*b]));
    let mut out = values.to_vec();
    let mut run: Vec<usize> = Vec::new();
    let mut close = |run: &mut Vec<usize>| {
        let mean = (run.iter().map(|&k| values[k]).sum::<f64>() / run.len().max(1) as f64).round();
        run.drain(..).for_each(|k| out[k] = mean);
    };
    for k in order {
        if run.first().is_some_and(|&first| values[k] - values[first] > tol) {
            close(&mut run);
        }
        run.push(k);
    }
    close(&mut run);
    out
}

/// What a number is: room (a gap, a padding, a distance) or the size of a box.
#[derive(Clone, Copy, PartialEq)]
enum Number {
    Room,
    Size,
}

/// How a node is laid out inside, as text, so that two nodes with the same text have the same numbers in the same order.
fn shape_of(node: &Node, items: &[Item]) -> String {
    fn of_line(l: &Line, items: &[Item]) -> String {
        let kids: Vec<String> = l.kids.iter().map(|k| format!("{}{:?}{}", shape_of(&k.node, items), k.place, k.offset > 0.5)).collect();
        format!("({}{:?}{}:{})", l.down, l.cross, l.size.is_some(), kids.join(","))
    }
    match node {
        Node::Item(i) => String::from(if items[*i].text { "t" } else { "b" }),
        Node::Pair { down, cross, .. } => format!("p{down}{cross:?}"),
        Node::Holder(_, a) => format!("h{:?}{}", a.main, of_line(&a.line, items)),
        Node::Line(l) => of_line(l, items),
    }
}

/// Every number a child lays out, in a fixed order: its distance from the edge, its size and what is inside it.
fn numbers(kid: &mut Kid, sizes: &mut [(f64, f64)], f: &mut dyn FnMut(&mut f64, Number)) {
    fn of_line(line: &mut Line, sizes: &mut [(f64, f64)], f: &mut dyn FnMut(&mut f64, Number)) {
        f(&mut line.gap, Number::Room);
        if let Some(size) = &mut line.size {
            f(size, Number::Size);
        }
        line.kids.iter_mut().for_each(|k| numbers(k, sizes, f));
    }
    f(&mut kid.offset, Number::Room);
    match &mut kid.node {
        Node::Item(i) => {
            f(&mut sizes[*i].0, Number::Size);
            f(&mut sizes[*i].1, Number::Size);
        }
        Node::Pair { size, .. } => f(size, Number::Size),
        Node::Holder(i, area) => {
            f(&mut sizes[*i].0, Number::Size);
            f(&mut sizes[*i].1, Number::Size);
            f(&mut area.pad.0, Number::Room);
            f(&mut area.pad.1, Number::Room);
            of_line(&mut area.line, sizes, f);
        }
        Node::Line(l) => of_line(l, sizes, f),
    }
}

fn alike(line: &mut Line, items: &[Item], sizes: &mut [(f64, f64)], tol: f64, unit: f64) {
    for kid in &mut line.kids {
        match &mut kid.node {
            Node::Holder(_, area) => alike(&mut area.line, items, sizes, tol, unit),
            Node::Line(l) => alike(l, items, sizes, tol, unit),
            Node::Item(_) | Node::Pair { .. } => {}
        }
    }
    let shapes: Vec<String> = line.kids.iter().map(|k| shape_of(&k.node, items)).collect();
    let mut done = vec![false; shapes.len()];
    for first in 0..shapes.len() {
        let group: Vec<usize> = (first..shapes.len()).filter(|&k| !done[k] && shapes[k] == shapes[first]).collect();
        group.iter().for_each(|&k| done[k] = true);
        if group.len() < 2 {
            continue;
        }
        let mut table: Vec<Vec<(f64, Number)>> = group
            .iter()
            .map(|&k| {
                let mut row = Vec::new();
                numbers(&mut line.kids[k], sizes, &mut |v, kind| row.push((*v, kind)));
                row
            })
            .collect();
        for slot in 0..table[0].len() {
            // Zero stays zero, and the thin rules and small marks of a drawing keep the sizes they have.
            let kind = table[0][slot].1;
            let members: Vec<usize> = (0..table.len()).filter(|&m| table[m][slot].0 > 0.5 && (kind == Number::Room || table[m][slot].0 >= 12.0 * unit)).collect();
            let mean = means(&members.iter().map(|&m| table[m][slot].0).collect::<Vec<_>>(), tol);
            members.iter().zip(mean).for_each(|(&m, v)| table[m][slot].0 = v);
        }
        for (row, &k) in table.iter().zip(&group) {
            let mut values = row.iter();
            numbers(&mut line.kids[k], sizes, &mut |v, _| *v = values.next().map_or(*v, |(w, _)| *w));
        }
    }
    // The shapes left where they were, written beside the line's children: their widths together, their heights together.
    let free: Vec<usize> = line.free.iter().map(|f| f.item).filter(|&i| !items[i].text).collect();
    for across in [true, false] {
        let size = |i: usize| if across { sizes[i].0 } else { sizes[i].1 };
        let members: Vec<usize> = free.iter().copied().filter(|&i| size(i) >= 12.0 * unit).collect();
        let mean = means(&members.iter().map(|&i| size(i)).collect::<Vec<_>>(), tol);
        for (&i, v) in members.iter().zip(mean) {
            *if across { &mut sizes[i].0 } else { &mut sizes[i].1 } = v;
        }
    }
}

/// Columns of rows of boxes of one size, with one gap between the rows and one between the boxes of a row, and the
/// boxes lined up from one row to the next, are grids.
fn grids(line: &mut Line, items: &[Item], sizes: &[(f64, f64)]) {
    for kid in &mut line.kids {
        match &mut kid.node {
            Node::Holder(_, area) => grids(&mut area.line, items, sizes),
            Node::Line(l) => {
                grids(l, items, sizes);
                grid(l, items, sizes);
            }
            Node::Item(_) | Node::Pair { .. } => {}
        }
    }
}

fn grid(line: &mut Line, items: &[Item], sizes: &[(f64, f64)]) {
    // Lines across a line that goes down, or down a line that goes across, each of the same number of boxes.
    let inner: Vec<&Line> = line.kids.iter().filter(|k| k.place == Cross::Start && k.offset < 0.5).filter_map(|k| if let Node::Line(r) = &k.node { Some(r) } else { None }).filter(|r| r.down != line.down && r.free.is_empty() && r.size.is_none() && r.grid.is_none()).collect();
    let count = inner.first().map_or(0, |r| r.kids.len());
    if !line.free.is_empty() || line.size.is_some() || inner.len() != line.kids.len() || inner.len() < 2 || !(2..=8).contains(&count) {
        return;
    }
    let cells: Vec<&Kid> = inner.iter().flat_map(|r| &r.kids).collect();
    let boxed = |k: &Kid| k.place == Cross::Start && k.offset < 0.5 && matches!(k.node, Node::Holder(..) | Node::Item(_)) && !items[cells_item(k)].text;
    let first = inner[0];
    let (a, b) = (first.kids[0].rect, first.kids[0].rect);
    let lined = |r: &Line| if line.down { (r.kids[0].rect.x - a.x).abs() < 1.0 } else { (r.kids[0].rect.y - b.y).abs() < 1.0 };
    let alike = |k: &Kid| {
        let (s, t) = (sizes[cells_item(k)], sizes[cells_item(cells[0])]);
        (s.0 - t.0).abs() < 0.5 && (s.1 - t.1).abs() < 0.5
    };
    if !inner.iter().all(|r| r.kids.len() == count && (r.gap - first.gap).abs() < 0.5 && lined(r)) || !cells.iter().all(|k| boxed(k) && alike(k)) {
        return;
    }
    let (columns, gaps) = if line.down { (count, (line.gap, first.gap)) } else { (inner.len(), (first.gap, line.gap)) };
    let width = columns as f64 * sizes[cells_item(cells[0])].0 + (columns - 1) as f64 * gaps.1;
    let mut lists: Vec<Vec<Kid>> = std::mem::take(&mut line.kids)
        .into_iter()
        .filter_map(|k| if let Node::Line(r) = k.node { Some(r.kids) } else { None })
        .collect();
    // A row of columns is read along its rows, as a grid is.
    let kids: Vec<Kid> = if line.down {
        lists.into_iter().flatten().collect()
    } else {
        let mut by_row: Vec<std::vec::IntoIter<Kid>> = lists.drain(..).map(Vec::into_iter).collect();
        (0..count).flat_map(|_| by_row.iter_mut().filter_map(Iterator::next).collect::<Vec<_>>()).collect()
    };
    line.kids = kids;
    line.grid = Some(Grid { columns, gaps, width });
    line.cross = Cross::Start;
}

/// The item a box or an item is.
fn cells_item(kid: &Kid) -> usize {
    match &kid.node {
        Node::Holder(i, _) | Node::Item(i) => *i,
        Node::Pair { first, .. } => *first,
        Node::Line(_) => 0,
    }
}

/// The boxes that hold others, with the way to each one's line from the slide's: the index of the child to go into at
/// each step.
fn holders_of(line: &Line, path: &mut Vec<usize>, out: &mut Vec<(usize, Vec<usize>)>) {
    for (k, kid) in line.kids.iter().enumerate() {
        path.push(k);
        match &kid.node {
            Node::Holder(i, area) => {
                out.push((*i, path.clone()));
                holders_of(&area.line, path, out);
            }
            Node::Line(l) => holders_of(l, path, out),
            Node::Item(_) | Node::Pair { .. } => {}
        }
        path.pop();
    }
}

fn line_at<'l>(mut line: &'l mut Line, path: &[usize]) -> &'l mut Line {
    for &k in path {
        line = match &mut line.kids[k].node {
            Node::Holder(_, area) => &mut area.line,
            Node::Line(l) => l,
            Node::Item(_) | Node::Pair { .. } => unreachable!("only a box or a line holds others"),
        };
    }
    line
}

/// The items a line draws in the order it draws them, those left where they were among them.
fn emitted_line(line: &Line, out: &mut Vec<usize>) {
    for at in 0..=line.kids.len() {
        out.extend(line.free.iter().filter(|f| f.before == at).map(|f| f.item));
        if let Some(kid) = line.kids.get(at) {
            emitted(&kid.node, out);
        }
    }
}

fn emitted(node: &Node, out: &mut Vec<usize>) {
    match node {
        Node::Item(i) => out.push(*i),
        Node::Pair { first, second, .. } => out.extend([*first, *second]),
        Node::Holder(i, area) => {
            out.push(*i);
            emitted_line(&area.line, out);
        }
        Node::Line(l) => emitted_line(l, out),
    }
}

/// The items a node lays out, in the order they are written: itself, then those on it.
fn held(node: &Node, out: &mut Vec<usize>) {
    match node {
        Node::Item(i) => out.push(*i),
        Node::Pair { first, second, .. } => out.extend([*first, *second]),
        Node::Holder(i, area) => {
            out.push(*i);
            held_line(&area.line, out);
        }
        Node::Line(l) => held_line(l, out),
    }
}

fn held_line(line: &Line, out: &mut Vec<usize>) {
    line.kids.iter().for_each(|k| held(&k.node, out));
}

/// Writes `f` right after `after` in the line that holds it, or first on it when `after` holds others. `origin` is
/// the top left corner of `line`.
fn insert_after(line: &mut Line, origin: (f64, f64), after: usize, f: usize) -> bool {
    for k in 0..line.kids.len() {
        let rect = line.kids[k].rect;
        let inner = if let Node::Line(l) = &line.kids[k].node {
            // A line of the same direction at the start of its parent is stretched across it.
            if l.down == line.down && line.cross == Cross::Start {
                if line.down { (line.start, rect.y) } else { (rect.x, line.start) }
            } else {
                (rect.x, rect.y)
            }
        } else {
            (rect.x, rect.y)
        };
        match &mut line.kids[k].node {
            Node::Item(i) if *i == after => {
                line.free.push(Free { item: f, before: k + 1, origin });
                return true;
            }
            Node::Pair { first, second, .. } if *first == after || *second == after => {
                line.free.push(Free { item: f, before: k + 1, origin });
                return true;
            }
            Node::Holder(i, area) if *i == after => {
                area.line.free.push(Free { item: f, before: 0, origin: (rect.x, rect.y) });
                return true;
            }
            Node::Holder(_, area) => {
                if insert_after(&mut area.line, (rect.x, rect.y), after, f) {
                    return true;
                }
            }
            Node::Line(l) => {
                if insert_after(l, inner, after, f) {
                    return true;
                }
            }
            Node::Item(_) | Node::Pair { .. } => {}
        }
    }
    false
}

/// Where the children of a line, and of the lines of the same direction inside it, start and end across it.
fn spans(line: &Line) -> Vec<(f64, f64)> {
    fn leaves(line: &Line, out: &mut Vec<(f64, f64)>) {
        for k in &line.kids {
            match &k.node {
                Node::Line(l) if l.down == line.down => leaves(l, out),
                _ => out.push(k.rect.span(!line.down)),
            }
        }
    }
    let mut out = Vec::new();
    leaves(line, &mut out);
    out
}

/// How the children of `line`, and of the lines of the same direction inside it, sit across it: all at the start, all
/// centred or all at the end of `reference` (or of their own extent); else each one at the side it is nearer to, with
/// its distance from that side. The distance is a wrapper's padding on both sides, so it fits in the line.
fn settle(line: &mut Line, reference: Option<(f64, f64)>, tol: f64) {
    let spans = spans(line);
    let (a, b) = reference.unwrap_or_else(|| (spans.iter().map(|s| s.0).fold(f64::MAX, f64::min), spans.iter().map(|s| s.1).fold(f64::MIN, f64::max)));
    let sides = |s: &(f64, f64)| (s.0 - a, b - s.1);
    let cross = if spans.iter().all(|s| sides(s).0 <= tol) {
        Cross::Start
    } else if spans.iter().all(|s| (sides(s).0 - sides(s).1).abs() <= tol) {
        Cross::Center
    } else if spans.iter().all(|s| sides(s).1 <= tol) {
        Cross::End
    } else {
        Cross::Start
    };
    fn apply(line: &mut Line, cross: Cross, (a, b): (f64, f64), tol: f64) {
        line.cross = cross;
        line.start = a;
        let down = line.down;
        for k in &mut line.kids {
            match &mut k.node {
                Node::Line(l) if l.down == down => apply(l, cross, (a, b), tol),
                node => {
                    let (s, e) = k.rect.span(!down);
                    let (near, far) = ((s - a).max(0.0), (b - e).max(0.0));
                    (k.place, k.offset) = match cross {
                        Cross::Start if near <= tol => (Cross::Start, 0.0),
                        Cross::Start if (near - far).abs() <= tol => (Cross::Center, 0.0),
                        Cross::Start if near <= far => (Cross::Start, near),
                        Cross::Start => (Cross::End, far),
                        _ => (Cross::Start, 0.0),
                    };
                    if let Node::Line(l) = node {
                        settle(l, None, tol);
                    }
                }
            }
        }
    }
    apply(line, cross, (a, b), tol);
    // A line as large as its content is as large as its largest child; where they sit at both sides of it, none
    // may span it, so its size is written.
    if reference.is_none() && cross == Cross::Start && spans.iter().any(|s| sides(s).0 > tol) {
        line.size = Some(b - a);
    }
}
