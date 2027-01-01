//! The rule of the flow that puts an element where a person let it go. The person moves pixels; this tries the changes
//! of the source that could put the element there (another place among its neighbours, the gap or the padding of what
//! holds it, its side across, how its container arranges what it holds), lays each one out, and keeps those that land
//! it where it was let go while moving the rest of the slide least and writing least. When no rule lands it there,
//! the last way is a free position, said as such.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::edit::{self, Side, Spot};
use crate::eval::DefInfo;
use crate::fonts::FontSet;
use crate::layout::{Item, Node, Pick};
use crate::{Files, compile};

/// What a person asked: the element on `line`, the `instance`-th one it draws, to have its top left corner at `to`;
/// `reach` is how far from it counts as there, in slide pixels; `free` whether a free position is one of the ways;
/// `symmetric` whether a padding written stays the same above and below, and left and right.
pub struct Want {
    pub line: usize,
    pub instance: usize,
    pub to: (f32, f32),
    pub reach: f32,
    pub free: bool,
    pub symmetric: bool,
}

/// One way to get there: the source written, the element's line in it, the change in words, where the element's top
/// left corner lands and how far that is from where it was let go, how much the rest of the slide moves, and how much
/// code it changes.
#[derive(Debug, Clone)]
pub struct Way {
    pub source: String,
    pub line: usize,
    pub says: String,
    pub at: (f32, f32),
    pub off: f32,
    pub moved: f32,
    pub cost: f32,
    /// How many of its two directions line up with another element or the slide: an edge or the middle on theirs.
    pub aligned: u8,
    steps: Vec<Step>,
    /// How far from where it was let go still counts as there: a few pixels, or, for a move to another place among
    /// its neighbours, the slot it snaps into.
    reach: f32,
}

impl Way {
    /// Whether it puts the element where it was let go, near enough to count.
    pub fn landed(&self) -> bool {
        self.off <= self.reach
    }

    /// Whether the rest of the slide stays where it was.
    pub fn still(&self) -> bool {
        self.moved <= self.reach.min(6.0)
    }

    /// Landing where it was let go comes first, then leaving the rest where it was; then moving the rest least, then
    /// writing least.
    fn rank(&self) -> (bool, bool, f32) {
        (!self.landed(), !self.still(), self.moved * 0.02 + self.cost + self.off * 0.05 - f32::from(self.aligned) * 0.6)
    }
}

fn by_rank(ways: &mut [Way]) {
    ways.sort_by(|a, b| a.rank().partial_cmp(&b.rank()).unwrap_or(std::cmp::Ordering::Equal));
}

/// A change of the source, made on the element's line (which a move changes) or on a line of its own.
#[derive(Debug, Clone)]
enum Step {
    Move(usize, Spot),
    /// Beside the element on that line, the two held in a new row or column.
    Beside(usize, Side),
    Mine(&'static str, Option<String>),
    /// On what holds the element, wherever its line is by then.
    Holder(&'static str, Option<String>),
}

fn apply(source: &str, line: usize, steps: &[Step]) -> Result<(String, usize), String> {
    let (mut s, mut l) = (source.to_string(), line);
    for step in steps {
        match step {
            Step::Move(target, spot) => {
                let e = edit::relocate(&s, l, *target, *spot)?;
                (s, l) = (e.source, e.line);
            }
            Step::Beside(target, side) => {
                let e = edit::beside(&s, l, *target, *side)?;
                (s, l) = (e.source, e.line);
            }
            Step::Mine(name, value) => s = edit::set_prop(&s, l, name, value.as_deref())?.source,
            Step::Holder(name, value) => {
                let at = edit::written_under(&s, l).ok_or("it stands at the top level")?;
                s = edit::set_prop(&s, at, name, value.as_deref())?.source;
            }
        }
    }
    Ok((s, l))
}

/// The first word of a line: the element, or the statement.
fn word(line: &str) -> &str {
    line.trim_start().split(|c: char| c.is_whitespace() || c == '(').next().unwrap_or("")
}

/// The source with every slide but the one holding `line` blanked, line for line: one slide lays out in a fraction of
/// the time of the deck, and every line keeps its number.
fn alone(source: &str, line: usize) -> String {
    let lines: Vec<&str> = source.lines().collect();
    let starts: Vec<usize> = (0..lines.len())
        .filter(|&i| {
            let l = lines[i];
            !l.starts_with(' ') && !l.trim().is_empty() && !l.trim_start().starts_with("//") && !l.starts_with("else")
        })
        .collect();
    let mut out: Vec<&str> = lines.clone();
    for (k, &s) in starts.iter().enumerate() {
        let e = starts.get(k + 1).copied().unwrap_or(lines.len());
        let holds = (s + 1..=e).contains(&line);
        if !holds && !matches!(word(lines[s]), "deck" | "use" | "let" | "def" | "table") {
            out[s..e].iter_mut().for_each(|l| *l = "");
        }
    }
    out.join("\n") + "\n"
}

/// Each line of `old`, found in `new` by its words and their turn among equal lines: a move shifts lines, not their
/// words.
fn follow(old: &str, new: &str) -> HashMap<usize, usize> {
    let key = |src: &str| {
        let mut seen: HashMap<String, usize> = HashMap::new();
        src.lines()
            .enumerate()
            .map(|(i, l)| {
                let n = seen.entry(l.trim().to_string()).or_insert(0);
                *n += 1;
                ((l.trim().to_string(), *n), i + 1)
            })
            .collect::<HashMap<_, _>>()
    };
    let (a, b) = (key(old), key(new));
    a.into_iter().filter_map(|(k, i)| b.get(&k).map(|&j| (i, j))).collect()
}

/// The numbers written after a property on a line, when they are plain numbers.
fn numbers(source: &str, line: usize, name: &str) -> Option<Vec<f32>> {
    edit::prop_text(source, line, name)?.split_whitespace().map(|w| w.parse().ok()).collect()
}

/// The four sides of a padding written with one to four numbers, as in CSS.
fn sides(n: &[f32]) -> Option<[f32; 4]> {
    match *n {
        [a] => Some([a; 4]),
        [a, b] => Some([a, b, a, b]),
        [a, b, c] => Some([a, b, c, b]),
        [a, b, c, d] => Some([a, b, c, d]),
        _ => None,
    }
}

/// The padding written on a line: none is no padding, and `None` is one that is not plain numbers.
fn paddings(source: &str, line: usize) -> Option<[f32; 4]> {
    numbers(source, line, "padding").map_or(Some([0.0; 4]), |n| sides(&n))
}

/// A padding with `side` set to `v`, and the side across from it too when `symmetric`, written as short as CSS allows.
fn padding(mut all: [f32; 4], side: usize, v: f32, symmetric: bool) -> String {
    all[side] = v;
    if symmetric {
        all[(side + 2) % 4] = v;
    }
    let [t, r, b, l] = all;
    match (t == b, r == l) {
        (true, true) if t == r => format!("{t}"),
        (true, true) => format!("{t} {r}"),
        (false, true) => format!("{t} {r} {b}"),
        _ => format!("{t} {r} {b} {l}"),
    }
}

/// The value written for a property: a padding of nothing is no padding.
fn written(name: &str, text: &str) -> Option<String> {
    (name != "padding" || text != "0").then(|| text.to_string())
}

/// A box without the padding written on its line: where what it holds stands.
fn inner(source: &str, line: usize, (x, y, w, h): (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    let [t, r, b, l] = paddings(source, line).unwrap_or([0.0; 4]);
    (x + l, y + t, (w - l - r).max(0.0), (h - t - b).max(0.0))
}

/// Every number written for a property anywhere in the deck: its rhythm, which a new value should keep.
fn rhythm(source: &str, name: &str) -> BTreeSet<i64> {
    source
        .lines()
        .flat_map(|l| {
            let words: Vec<&str> = l.split_whitespace().collect();
            let at = words.iter().position(|w| *w == name);
            at.map(|a| words[a + 1..].iter().map_while(|w| w.parse::<f32>().ok()).map(|v| v.round() as i64).collect::<Vec<_>>()).unwrap_or_default()
        })
        .collect()
}

/// The x, y, width and height of every shape an element draws, in the order they are drawn; a line of text is its start,
/// its baseline, how far it runs and its size.
fn shapes(n: &Node) -> Vec<[f32; 4]> {
    fn walk(n: &Node, out: &mut Vec<[f32; 4]>) {
        for i in &n.items {
            out.push(match i {
                Item::Rect { x, y, w, h, .. } | Item::Ellipse { x, y, w, h, .. } => [*x, *y, *w, *h],
                Item::Path { bbox, .. } => [bbox.0, bbox.1, bbox.2, bbox.3],
                Item::Text(t) => [t.x, t.baseline, t.glyphs.last().map_or(0.0, |g| g.x + g.advance - t.x), t.size],
                Item::Image { draw, .. } => [draw.0, draw.1, draw.2, draw.3],
            });
        }
        n.children.iter().for_each(|c| walk(c, out));
    }
    let mut out = Vec::new();
    walk(n, &mut out);
    out
}

/// How far across the slide an element draws, left and right: a text stretched across its container draws only its words.
fn ink(n: &Node) -> Option<(f32, f32)> {
    shapes(n).iter().map(|f| (f[0], f[0] + f[2])).reduce(|(l, r), (a, b)| (l.min(a), r.max(b)))
}

/// What an element draws, every shape and line of text placed from its first one: equal for two layouts when the
/// element looks the same wherever it stands. Also where that first one is on the slide, or its box when it draws
/// nothing: what the person sees move.
fn drawn(n: &Node) -> ((f32, f32), Vec<[f32; 4]>) {
    let mut out = shapes(n);
    let (x0, y0) = out.first().map_or((n.bounds.0, n.bounds.1), |f| (f[0], f[1]));
    out.iter_mut().for_each(|f| (f[0], f[1]) = (f[0] - x0, f[1] - y0));
    ((x0, y0), out)
}

/// Where an element starts drawing, and how far across it draws.
type Look = ((f32, f32), (f32, f32));

fn look(n: &Node) -> Option<Look> {
    Some((drawn(n).0, ink(n)?))
}

struct Laid {
    picks: Vec<Pick>,
    root: Node,
    warnings: usize,
    defs: Vec<DefInfo>,
}

impl Laid {
    fn of(source: &str, files: &dyn Files, fonts: &mut FontSet, line: usize) -> Option<Laid> {
        let c = compile(source, files, fonts);
        if c.diagnostics.iter().any(|d| !d.warning) {
            return None;
        }
        let (page, picks) = c.pages.iter().find_map(|p| {
            let picks = p.outline().0;
            picks.iter().any(|b| b.line == line).then_some((p, picks))
        })?;
        Some(Laid { picks, root: page.root.clone(), warnings: c.diagnostics.len(), defs: c.defs })
    }

    /// The node drawn for the `instance`-th element of `line`, found as the outline finds its elements.
    fn node(&self, line: usize, instance: usize) -> Option<&Node> {
        fn walk<'a>(n: &'a Node, above: Option<usize>, line: usize, left: &mut usize) -> Option<&'a Node> {
            let mine = n.origin.first().filter(|o| o.file.is_empty()).map(|o| o.line);
            if mine == Some(line) && above != Some(line) {
                if *left == 0 {
                    return Some(n);
                }
                *left -= 1;
            }
            n.children.iter().find_map(|c| walk(c, mine.or(above), line, left))
        }
        walk(&self.root, None, line, &mut { instance })
    }

    fn nth(&self, line: usize, instance: usize) -> Option<usize> {
        self.picks.iter().enumerate().filter(|(_, b)| b.line == line).nth(instance).map(|(i, _)| i)
    }

    /// For each element, its turn among those drawn from the same line.
    fn turns(&self) -> Vec<usize> {
        let mut seen: HashMap<usize, usize> = HashMap::new();
        self.picks
            .iter()
            .map(|p| {
                let n = seen.entry(p.line).or_insert(0);
                *n += 1;
                *n - 1
            })
            .collect()
    }

    fn within(&self, i: usize, of: usize) -> bool {
        let mut at = Some(i);
        while let Some(a) = at {
            if a == of {
                return true;
            }
            at = self.picks[a].parent;
        }
        false
    }
}

/// A place the element could take in the structure.
struct Slot {
    step: Step,
    says: String,
    /// What holds it there.
    kind: &'static str,
    /// Whether it changes container.
    elsewhere: bool,
}

/// A change made first, with the spaces tried on top of it.
struct Prefix {
    steps: Vec<Step>,
    says: String,
    kind: &'static str,
    cost: f32,
    /// When set, only the element's own padding is tried on top of it, on these axes (`true` is vertical).
    own: Option<&'static [bool]>,
}

/// The sides an element can be placed on in a container of this kind.
fn places(kind: &str) -> &'static [&'static str] {
    match kind {
        "column" | "slide" | "list" => &["left", "center", "right"],
        "row" => &["top", "middle", "bottom"],
        "stack" => &["top_left", "top", "top_right", "left", "center", "right", "bottom_left", "bottom", "bottom_right"],
        _ => &[],
    }
}

/// One drag, and everything its ways are measured against.
struct Search<'a> {
    files: &'a dyn Files,
    fonts: &'a mut FontSet,
    want: &'a Want,
    /// The slide alone.
    small: String,
    base: Laid,
    me: usize,
    mine: Pick,
    parent: Option<Pick>,
    /// What the element draws now.
    looks: Vec<[f32; 4]>,
    /// Where what it draws should go: moved as much as its corner was.
    aim: (f32, f32),
    /// Where each element that holds nothing starts drawing, and how wide it draws, other than the element and what it
    /// holds: how much the rest moves is measured on what is seen. A container moves with what it holds; a box that
    /// only narrows around its words does not move.
    rest: Vec<(usize, usize, Look)>,
    /// The lines it can line up on: the edges and middles of the slide and of every other element, its box and what
    /// it draws.
    lines: (Vec<f32>, Vec<f32>),
    tried: HashSet<String>,
}

impl<'a> Search<'a> {
    fn new(source: &str, files: &'a dyn Files, fonts: &'a mut FontSet, want: &'a Want) -> Result<Self, String> {
        let small = alone(source, want.line);
        let base = Laid::of(&small, files, fonts, want.line).ok_or("the slide does not lay out: fix its errors first")?;
        let me = base.nth(want.line, want.instance).ok_or("this element is not on the slide")?;
        let mine = base.picks[me].clone();
        let (seen, looks) = base.node(want.line, want.instance).map(drawn).ok_or("this element is not on the slide")?;
        let parent = mine.parent.map(|p| base.picks[p].clone());
        let aim = (seen.0 + (want.to.0 - mine.bounds.0), seen.1 + (want.to.1 - mine.bounds.1));
        let turns = base.turns();
        let rest = base
            .picks
            .iter()
            .enumerate()
            .filter(|&(i, _)| !base.within(i, me) && !base.picks.iter().any(|q| q.parent == Some(i)))
            .filter_map(|(i, p)| Some((p.line, turns[i], look(base.node(p.line, turns[i])?)?)))
            .collect();
        let (mut xs, mut ys): (Vec<f32>, Vec<f32>) = (Vec::new(), Vec::new());
        for (i, p) in base.picks.iter().enumerate().filter(|&(i, _)| !base.within(i, me)) {
            let (x, y, w, h) = inner(&small, p.line, p.bounds);
            xs.extend([x, x + w / 2.0, x + w]);
            ys.extend([y, y + h / 2.0, y + h]);
            if let Some((l, r)) = base.node(p.line, turns[i]).and_then(ink) {
                xs.extend([l, (l + r) / 2.0, r]);
            }
        }
        Ok(Search { files, fonts, want, small, base, me, mine, parent, looks, aim, rest, lines: (xs, ys), tried: HashSet::new() })
    }

    fn alone_line(&self, b: &Pick) -> bool {
        self.base.picks.iter().filter(|o| o.line == b.line).count() == 1
    }

    /// What can take it in: a container written once, not one a loop draws again and again.
    fn holds(&self, b: &Pick) -> bool {
        if !self.alone_line(b) {
            return false;
        }
        let h = word(self.small.lines().nth(b.line.wrapping_sub(1)).unwrap_or(""));
        match self.base.defs.iter().find(|d| d.name == h) {
            Some(d) => d.takes_content,
            None => crate::props::CONTAINERS.contains(&b.kind) && h == b.kind && b.kind != "plot" && b.kind != "table",
        }
    }

    /// Whether it stands on a line of its own, under the line of what holds it.
    fn movable(&self, b: &Pick) -> bool {
        b.parent.is_some_and(|p| self.alone_line(b) && edit::written_under(&self.small, b.line) == Some(self.base.picks[p].line))
    }

    /// The place the element takes in the container `c`, by where its middle is along the container's direction.
    fn slot_in(&self, at: (f32, f32), c: usize) -> Option<Slot> {
        let laid = &self.base;
        let holder = &laid.picks[c];
        let all: Vec<usize> = (0..laid.picks.len()).filter(|&i| laid.picks[i].parent == Some(c) && i != self.me).collect();
        let kids: Vec<usize> = all.iter().copied().filter(|&i| self.movable(&laid.picks[i])).collect();
        let (step, says) = if all.is_empty() || holder.kind == "stack" {
            (Step::Move(holder.line, Spot::Inside), format!("into line {}", holder.line))
        } else {
            let across = holder.kind == "row";
            let mid = |i: usize| {
                let (x, y, w, h) = laid.picks[i].bounds;
                if across { x + w / 2.0 } else { y + h / 2.0 }
            };
            let p = if across { at.0 } else { at.1 };
            match kids.iter().find(|&&i| mid(i) > p) {
                Some(&k) => (Step::Move(laid.picks[k].line, Spot::Before), format!("before line {}", laid.picks[k].line)),
                None => {
                    let last = *kids.last()?;
                    (Step::Move(laid.picks[last].line, Spot::After), format!("after line {}", laid.picks[last].line))
                }
            }
        };
        // Where it is already: next to the same neighbours in the same container.
        if self.mine.parent == Some(c) {
            let siblings: Vec<usize> = (0..laid.picks.len()).filter(|&i| laid.picks[i].parent == Some(c) && self.movable(&laid.picks[i])).collect();
            let k = siblings.iter().position(|&i| i == self.me)?;
            let same = match &step {
                Step::Move(t, Spot::Before) => siblings.get(k + 1).is_some_and(|&n| laid.picks[n].line == *t),
                Step::Move(t, Spot::After) => k > 0 && siblings.get(k - 1).is_some_and(|&n| laid.picks[n].line == *t),
                _ => false,
            };
            if same {
                return None;
            }
        }
        Some(Slot { step, says, kind: holder.kind, elsewhere: self.mine.parent != Some(c) })
    }

    /// The places in the structure it could take, from the middle of where it was let go, as the person sees it: the
    /// place under the pointer, and the place among the neighbours it has now: a large element let go over a container
    /// next to it is more often moved past it than into it. Every container under that point is tried, not only the
    /// innermost: one that fills what holds it hides it.
    fn slots(&self) -> Vec<Slot> {
        let mut slots: Vec<Slot> = Vec::new();
        if !self.movable(&self.mine) {
            return slots;
        }
        let laid = &self.base;
        let (w, h) = (self.mine.bounds.2, self.mine.bounds.3);
        let middle = (self.want.to.0 + w / 2.0, self.want.to.1 + h / 2.0);
        let under: Vec<usize> = (0..laid.picks.len())
            .filter(|&i| {
                let (x, y, w, h) = laid.picks[i].bounds;
                middle.0 >= x && middle.0 <= x + w && middle.1 >= y && middle.1 <= y + h && self.holds(&laid.picks[i]) && !laid.within(i, self.me)
            })
            .chain(self.mine.parent)
            .collect();
        for &c in &under {
            if let Some(slot) = self.slot_in(middle, c)
                && !slots.iter().any(|s| s.says == slot.says)
            {
                slots.push(slot);
            }
        }
        // Let go beside an element that stands alone across its container, it goes beside it: the two in a new row in a
        // column, in a new column in a row.
        for &c in &under {
            let across = laid.picks[c].kind == "row";
            if !matches!(laid.picks[c].kind, "row" | "column" | "slide" | "list") {
                continue;
            }
            for (_, b) in laid.picks.iter().enumerate().filter(|(x, b)| b.parent == Some(c) && *x != self.me && self.movable(b) && !laid.within(self.me, *x)) {
                let (mut bx, by, mut bw, bh) = b.bounds;
                if let Some((l, r)) = laid.node(b.line, 0).and_then(ink) {
                    (bx, bw) = (l, r - l);
                }
                let side = if across {
                    (middle.0 >= bx && middle.0 <= bx + bw).then_some(if middle.1 < by + bh / 2.0 { Side::Above } else { Side::Below })
                } else {
                    (middle.1 >= by && middle.1 <= by + bh).then_some(if middle.0 < bx + bw / 2.0 { Side::Left } else { Side::Right })
                };
                let Some(side) = side else { continue };
                let kind = if across { "column" } else { "row" };
                slots.push(Slot { step: Step::Beside(b.line, side), says: format!("beside line {}, in a new {kind}", b.line), kind, elsewhere: true });
            }
        }
        slots
    }

    /// Lays out the source the steps write and measures it against what was asked; `None` when they do not apply, were
    /// tried already, or do not leave the element looking the same.
    fn weigh(&mut self, steps: &[Step], says: String, cost: f32, reach: f32) -> Option<Way> {
        let (s, l) = apply(&self.small, self.want.line, steps).ok()?;
        if !self.tried.insert(s.clone()) {
            return None;
        }
        let laid = Laid::of(&s, self.files, self.fonts, l)?;
        // A way that the compiler warns about, something out of its box, is not a way.
        if laid.warnings > self.base.warnings {
            return None;
        }
        let at = laid.nth(l, self.want.instance)?;
        // A way moves the element, never reshapes it: a padding inside a box of fixed size squeezes what it holds.
        let (b, now) = laid.node(l, self.want.instance).map(drawn)?;
        if now.len() != self.looks.len() || now.iter().zip(&self.looks).any(|(a, b)| a.iter().zip(b).any(|(p, q)| (p - q).abs() > 1.0)) {
            return None;
        }
        let off = (b.0 - self.aim.0).abs() + (b.1 - self.aim.1).abs();
        let map = follow(&self.small, &s);
        let mut moved = 0.0;
        for (line, k, ((x, y), (l, r))) in &self.rest {
            let Some(nl) = map.get(line) else { continue };
            if let Some(((x2, y2), (l2, r2))) = laid.node(*nl, *k).and_then(look) {
                moved += (x - x2).abs() + (y - y2).abs() + ((r - l) - (r2 - l2)).abs();
            }
        }
        let (x, y, w, h) = inner(&s, l, laid.picks[at].bounds);
        let (left, right) = laid.node(l, self.want.instance).and_then(ink).unwrap_or((x, x + w));
        let on = |mine: &[f32], theirs: &[f32]| mine.iter().any(|m| theirs.iter().any(|t| (m - t).abs() < 1.0));
        let aligned = u8::from(on(&[left, (left + right) / 2.0, right], &self.lines.0)) + u8::from(on(&[y, y + h / 2.0, y + h], &self.lines.1));
        Some(Way { source: s, line: l, says, at: (b.0, b.1), off, moved, cost, aligned, steps: steps.to_vec(), reach })
    }

    /// The ways that keep the element where it is in the structure and change how what holds it places it or arranges
    /// what it holds; and the changes the spaces are then tried on top of.
    fn holder_ways(&mut self, p: &Pick, ways: &mut Vec<Way>, prefixes: &mut Vec<Prefix>) {
        let reach = self.want.reach;
        prefixes.push(Prefix { steps: Vec::new(), says: String::new(), kind: p.kind, cost: 0.0, own: None });
        for side in places(p.kind) {
            let step = Step::Mine("place", Some(side.to_string()));
            let way = self.weigh(std::slice::from_ref(&step), format!("place {side}"), 1.0, reach);
            // Where a side alone does not land it, the element's own padding on top of it can: in a centred column the
            // padding alone moves it by half as much, and `place left` first makes it move by the whole.
            if way.as_ref().is_some_and(|w| !w.landed()) {
                prefixes.push(Prefix { steps: vec![step], says: format!("place {side}, "), kind: p.kind, cost: 1.0, own: Some(match p.kind { "row" => &[true], "stack" => &[false, true], _ => &[false] }) });
            }
            ways.extend(way);
        }
        // What holds it, held where it is: centred or at the end, what it holds moves when one of them grows; at the
        // start, with the padding that keeps them all in place, it does not.
        let main = if p.kind == "row" { "align" } else { "valign" };
        let held = edit::prop_text(&self.small, p.line, main);
        if matches!(held.as_deref(), Some("middle" | "bottom" | "center" | "right"))
            && let Some(pad) = paddings(&self.small, p.line)
        {
            let (side, from) = if p.kind == "row" { (3, p.bounds.0) } else { (0, p.bounds.1) };
            let first = self.base.picks.iter().filter(|b| b.parent == self.mine.parent).map(|b| if side == 3 { b.bounds.0 } else { b.bounds.1 }).fold(f32::MAX, f32::min);
            let text = padding(pad, side, (first - from).round().max(0.0), self.want.symmetric);
            let start = if p.kind == "row" { "left" } else { "top" };
            let steps = vec![Step::Holder(main, Some(start.to_string())), Step::Holder("padding", written("padding", &text))];
            prefixes.push(Prefix { steps, says: format!("{main} {start}, padding {text} on line {}, ", p.line), kind: p.kind, cost: 1.0, own: None });
        }
        let arrange: &[(&str, &[&str])] = match p.kind {
            "column" | "slide" => &[("valign", &["top", "middle", "bottom", "between"]), ("align", &["left", "center", "right"])],
            "row" => &[("align", &["left", "center", "right", "between"]), ("valign", &["top", "middle", "bottom"])],
            _ => &[],
        };
        for (name, values) in arrange {
            for v in *values {
                ways.extend(self.weigh(&[Step::Holder(name, Some(v.to_string()))], format!("{name} {v} on line {}", p.line), 1.5, reach));
            }
        }
    }

    /// The ways that take a place in the structure, staying where it is or taking it; changing container costs more
    /// than moving among the same neighbours, so of two ways that land it, the smaller change to the structure wins.
    fn slot_ways(&mut self, slots: Vec<Slot>, ways: &mut Vec<Way>, prefixes: &mut Vec<Prefix>) {
        // Moved among its neighbours it snaps into the slot: near is enough, as far as half its own size.
        let snap = (self.mine.bounds.2.min(self.mine.bounds.3) / 2.0).max(self.want.reach * 4.0);
        for Slot { step, says, kind, elsewhere } in slots {
            let cost = if elsewhere { 2.0 } else { 1.0 };
            let mut found: Vec<Way> = Vec::new();
            found.extend(self.weigh(std::slice::from_ref(&step), format!("moves {says}"), cost, snap));
            for side in places(kind) {
                found.extend(self.weigh(&[step.clone(), Step::Mine("place", Some(side.to_string()))], format!("moves {says}, place {side}"), cost + 1.0, snap));
            }
            // When it lands there, that is the move; only when it does not are the spaces tried to bring it closer.
            if !found.iter().any(|w| w.landed()) {
                prefixes.push(Prefix { steps: vec![step], says: format!("moves {says}, "), kind, cost, own: None });
            }
            ways.extend(found);
        }
    }

    /// The precision: the spaces of what holds it, found by trying values on top of `prefix`. The first guess moves it
    /// by as much as it is off, the next ones follow the line through the last two tries; values already in the deck's
    /// rhythm nearby are tried too.
    fn spaces(&mut self, prefix: &Prefix) -> Vec<Way> {
        let want = self.want;
        let mut ways = Vec::new();
        let Ok((after, l)) = apply(&self.small, want.line, &prefix.steps) else { return ways };
        let holder = edit::written_under(&after, l);
        let start = Laid::of(&after, self.files, self.fonts, l).and_then(|laid| laid.node(l, want.instance).map(|n| drawn(n).0));
        let (Some(hl), Some(start)) = (holder, start) else { return ways };
        let along_y = prefix.kind != "row";
        let pad = paddings(&after, hl);
        let own = paddings(&after, l);
        let gap = numbers(&after, hl, "gap").map_or(Some(0.0), |n| n.first().copied());
        // The gap of what holds it along its direction; its padding at the top and on the left; and the element's own
        // padding at the top and on the left, which moves it alone, as a margin would.
        let room: [(&'static str, usize, bool, bool); 5] = [("gap", 0, along_y, false), ("padding", 0, true, false), ("padding", 3, false, false), ("padding", 0, true, true), ("padding", 3, false, true)];
        for (name, side, y, mine) in room {
            if prefix.own.is_some_and(|axes| !mine || !axes.contains(&y)) {
                continue;
            }
            let sides_now = if mine { own } else { pad };
            let now = if name == "gap" { gap } else { sides_now.map(|p| p[side]) };
            let Some(now) = now else { continue };
            let value = |v: f32| -> String {
                let v = v.round().max(0.0);
                if name == "gap" {
                    return format!("{v}");
                }
                padding(sides_now.unwrap_or([0.0; 4]), side, v, want.symmetric)
            };
            let target = if y { self.aim.1 } else { self.aim.0 };
            let begin = if y { start.1 } else { start.0 };
            if (target - begin).abs() < 0.5 {
                continue;
            }
            let steps = |text: &str| [prefix.steps.clone(), vec![if mine { Step::Mine(name, written(name, text)) } else { Step::Holder(name, written(name, text)) }]].concat();
            let whose = if mine { format!("its own {name}") } else { name.to_string() };
            let place = if mine { format!("line {l}") } else { format!("line {hl}") };
            let (mut v0, mut c0) = (now, begin);
            let mut v1 = (now + (target - begin)).max(0.0);
            for _ in 0..4 {
                let text = value(v1);
                // A change on what holds it reaches its neighbours too: of two that land it, the element's own wins.
                let cost = prefix.cost + if mine { 1.0 } else { 1.2 };
                let Some(w) = self.weigh(&steps(&text), format!("{}{whose} {text} on {place}", prefix.says), cost, want.reach) else { break };
                let c1 = if y { w.at.1 } else { w.at.0 };
                ways.push(w);
                if (c1 - target).abs() < 0.5 || (c1 - c0).abs() < 0.5 {
                    break;
                }
                let next = (v1 + (target - c1) * (v1 - v0) / (c1 - c0)).max(0.0);
                (v0, c0, v1) = (v1, c1, next);
            }
            for b in rhythm(&self.small, name).into_iter().filter(|b| (*b as f32 - v1).abs() <= want.reach * 2.0) {
                let text = value(b as f32);
                let cost = prefix.cost + if mine { 0.5 } else { 0.7 };
                ways.extend(self.weigh(&steps(&text), format!("{}{whose} {text} on {place}, in the deck's rhythm", prefix.says), cost, want.reach));
            }
        }
        ways
    }

    /// What follows it in its container moved with it: the space after it, as much as it moved, puts them back. Not
    /// with symmetric paddings, where the space before it would grow as much.
    fn put_back(&mut self, ways: &mut Vec<Way>) {
        let Some(kind) = self.parent.as_ref().map(|p| p.kind) else { return };
        if kind == "stack" || self.want.symmetric {
            return;
        }
        let (side, along) = if kind == "row" { (1, self.want.to.0 - self.mine.bounds.0) } else { (2, self.want.to.1 - self.mine.bounds.1) };
        let tries: Vec<Way> = ways.iter().filter(|w| w.landed() && !w.still()).take(6).cloned().collect();
        for w in tries {
            let Some(own) = paddings(&w.source, w.line) else { continue };
            let after = (own[side] - along).round();
            if after < 0.0 || after == own[side] {
                continue;
            }
            let text = padding(own, side, after, false);
            let steps = [w.steps.clone(), vec![Step::Mine("padding", written("padding", &text))]].concat();
            ways.extend(self.weigh(&steps, format!("{}, its own padding {text} on line {}", w.says, w.line), w.cost + 1.0, w.reach));
        }
    }
}

/// The ways to put the element where `want` says, best first.
pub fn fit(source: &str, files: &dyn Files, fonts: &mut FontSet, want: &Want) -> Result<Vec<Way>, String> {
    // Without the free position, an element placed with `at` goes back into the flow: every way starts from there.
    let unfreed;
    let source = if !want.free && edit::prop_text(source, want.line, "at").is_some() {
        unfreed = edit::set_prop(source, want.line, "at", None)?.source;
        unfreed.as_str()
    } else {
        source
    };
    let mut search = Search::new(source, files, fonts, want)?;
    let mut ways: Vec<Way> = Vec::new();
    let mut prefixes: Vec<Prefix> = Vec::new();
    if let Some(p) = search.parent.clone() {
        search.holder_ways(&p, &mut ways, &mut prefixes);
    }
    let slots = search.slots();
    search.slot_ways(slots, &mut ways, &mut prefixes);
    for prefix in &prefixes {
        ways.extend(search.spaces(prefix));
    }
    by_rank(&mut ways);
    search.put_back(&mut ways);
    // The last way: a free position in what holds it.
    if want.free
        && let Some(p) = search.parent.clone()
    {
        let (x, y) = ((want.to.0 - p.bounds.0).round(), (want.to.1 - p.bounds.1).round());
        ways.extend(search.weigh(&[Step::Mine("at", Some(format!("{x} {y}")))], format!("free, at {x} {y}"), 15.0, want.reach));
    }
    by_rank(&mut ways);
    // The ways were found on the slide alone; the same changes on the whole deck give the same lines.
    Ok(ways
        .into_iter()
        .take(8)
        .filter_map(|w| {
            let (source, line) = apply(source, want.line, &w.steps).ok()?;
            Some(Way { source, line, ..w })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laid(src: &str, line: usize) -> Laid {
        Laid::of(src, &HashMap::<String, String>::new(), &mut FontSet::new(), line).unwrap()
    }

    /// The box of the element on `line`, laid out from the slide alone.
    fn bounds(src: &str, line: usize) -> (f32, f32, f32, f32) {
        laid(src, line).picks.iter().find(|p| p.line == line).unwrap().bounds
    }

    fn ways(src: &str, line: usize, to: (f32, f32)) -> Vec<Way> {
        ways_with(src, line, to, true)
    }

    fn ways_with(src: &str, line: usize, to: (f32, f32), free: bool) -> Vec<Way> {
        let mut fonts = FontSet::new();
        fit(src, &HashMap::<String, String>::new(), &mut fonts, &Want { line, instance: 0, to, reach: 6.0, free, symmetric: false }).unwrap()
    }

    #[test]
    fn symmetric_paddings_stay_the_same_on_both_sides() {
        let b = bounds(DECK, 5);
        let w = fit(DECK, &HashMap::<String, String>::new(), &mut FontSet::new(), &Want { line: 5, instance: 0, to: (b.0, b.1 + 100.0), reach: 6.0, free: false, symmetric: true }).unwrap();
        assert!(!w.is_empty());
        for x in &w {
            for l in x.source.lines() {
                let n = l.split(" padding ").nth(1).map(|r| r.split_whitespace().map_while(|v| v.parse::<f32>().ok()).count());
                assert!(n.is_none_or(|n| n <= 2), "{}: {l}", x.says);
            }
        }
        assert!(w[0].landed(), "it still gets there, by another rule: {w:#?}");
    }

    const DECK: &str = "deck page 1000 600\nslide padding 50\n  column gap 20\n    text \"A\" size 40\n    text \"B\" size 40\n  rect w 100 h 100 fill #000\n";

    #[test]
    fn let_go_lower_the_space_above_grows() {
        let b = bounds(DECK, 5);
        let w = ways(DECK, 5, (b.0, b.1 + 100.0));
        let best = &w[0];
        assert!(best.off <= 6.0 && best.says.starts_with("its own padding 100 0 0 on line 5"), "the space above it, its own, which leaves its neighbour above where it is: {w:#?}");
        assert!(best.source.contains("    text \"B\" size 40 padding 100 0 0\n"), "{}", best.source);
        assert!(w.iter().any(|x| x.says.starts_with("gap 120 on line 3") && x.off <= 6.0), "the gap is another way: {w:#?}");
    }

    #[test]
    fn let_go_below_its_neighbour_it_moves_after_it() {
        let (a, b) = (bounds(DECK, 4), bounds(DECK, 5));
        let w = ways(DECK, 4, (a.0, b.1 + b.3 + 20.0 - a.3));
        assert!(w[0].says.starts_with("moves after line 5") || w[0].says.starts_with("moves before line"), "{w:#?}");
        assert!(w[0].source.contains("    text \"B\" size 40\n    text \"A\" size 40\n"), "{}", w[0].source);
    }

    #[test]
    fn where_no_rule_lands_it_the_last_way_is_free_and_says_so() {
        let w = ways(DECK, 6, (733.0, 41.0));
        assert!(w.iter().any(|x| x.says.starts_with("free, at") && x.off <= 6.0), "{w:#?}");
        let best = &w[0];
        assert!(best.off <= 6.0, "the best way lands it there: {best:#?}");
    }

    #[test]
    fn without_the_free_position_only_rules_are_offered() {
        let w = ways_with(DECK, 6, (733.0, 41.0), false);
        assert!(!w.is_empty() && w.iter().all(|x| !x.says.starts_with("free") && !x.source.contains(" at ")), "{w:#?}");
    }

    #[test]
    fn without_the_free_position_an_element_placed_with_at_goes_back_into_the_flow() {
        let deck = DECK.replace("fill #000\n", "fill #000 at 700 40\n");
        let w = ways_with(&deck, 6, (50.0, 300.0), false);
        assert!(!w.is_empty() && w.iter().all(|x| !x.source.contains(" at ")), "{w:#?}");
    }

    #[test]
    fn a_way_never_changes_the_shape_of_what_is_dragged() {
        let deck = "deck page 1000 600\nslide padding 50\n  column gap 20\n    text \"A\" size 40\n    stack w 100 h 100\n      ellipse fill #000\n";
        let w = ways_with(deck, 5, (450.0, 116.0), false);
        assert!(!w.is_empty(), "{w:#?}");
        for x in &w {
            let b = bounds(&x.source, 6);
            assert!((b.2 - 100.0).abs() < 1.0 && (b.3 - 100.0).abs() < 1.0, "the disc stays a 100 px circle: {} gives {b:?}", x.says);
        }
    }

    #[test]
    fn in_a_centred_column_the_others_stay_where_they_are() {
        let deck = "deck page 1000 600\nslide padding 50\n  column grow 1 valign middle gap 20\n    text \"A\" size 40\n    text \"B\" size 40\n";
        let b = bounds(deck, 5);
        let w = ways_with(deck, 5, (b.0, b.1 + 80.0), false);
        let best = &w[0];
        assert!(best.landed(), "{w:#?}");
        assert!((bounds(&best.source, 4).1 - bounds(deck, 4).1).abs() < 1.0, "A stays where it is: {}
{}", best.says, best.source);
    }

    #[test]
    fn a_way_never_pushes_what_a_box_holds_out_of_it() {
        let deck = "deck page 1000 600\nslide padding 50\n  text \"A\" size 40\n  row h 120 valign middle\n    rect w 100 h 100 fill #000\n";
        let w = ways_with(deck, 4, (50.0, 250.0), false);
        assert!(w.iter().all(|x| !x.source.lines().nth(3).unwrap().contains("padding")), "no padding inside the row: {w:#?}");
        assert!(w[0].landed(), "{w:#?}");
    }

    #[test]
    fn nothing_moves_into_what_a_loop_draws() {
        let deck = "deck page 1000 600\nslide padding 50 gap 40\n  row h 200 gap 20\n    for i in range(3)\n      stack grow 1 fill #ccc\n  text \"A\" size 40\n";
        let w = ways_with(deck, 6, (60.0, 60.0), false);
        assert!(w.iter().all(|x| !x.says.contains("into line 5")), "{w:#?}");
    }

    #[test]
    fn let_go_beside_an_element_of_a_column_it_goes_beside_it_in_a_row() {
        let deck = "deck page 1000 600\nslide padding 50\n  column gap 20\n    text \"Tempo\" size 80\n    rect w 100 h 100 fill #000\n    text \"sub\" size 30\n";
        let (_, right) = laid(deck, 4).node(4, 0).and_then(ink).unwrap();
        let w = ways_with(deck, 5, (right + 40.0, bounds(deck, 4).1), false);
        assert!(w[0].landed() && w[0].says.starts_with("moves beside line 4, in a new row"), "{w:#?}");
        assert!(w[0].source.contains("    row valign middle") && w[0].source.contains("
      text \"Tempo\" size 80
      rect w 100 h 100 fill #000
"), "{}", w[0].source);
    }

    #[test]
    fn of_two_ways_that_land_it_the_one_on_a_line_of_the_others_wins() {
        // B let go 4 px right of the left edge of A: its own padding lands it there, staying on the left keeps it on that edge.
        let deck = "deck page 1000 600\nslide padding 50\n  column gap 20\n    text \"Alpha wide\" size 40\n    text \"B\" size 40\n";
        let (a, b) = (bounds(deck, 4), bounds(deck, 5));
        let w = ways_with(deck, 5, (a.0 + 4.0, b.1), false);
        assert!(w[0].landed() && w[0].aligned >= 1 && (w[0].at.0 - a.0).abs() < 1.0, "{w:#?}");
    }

    #[test]
    fn in_a_centred_column_an_element_can_be_aligned_to_the_left_edge_of_a_sibling() {
        let deck = "deck page 1000 600\nslide padding 50\n  column align center gap 20\n    text \"Alpha wide line\" size 40\n    text \"B\" size 40\n";
        let (a, b) = (bounds(deck, 4), bounds(deck, 5));
        let w = ways_with(deck, 5, (a.0, b.1), false);
        let way = w.iter().find(|x| x.landed() && x.still());
        assert!(way.is_some_and(|x| x.says.contains("place left") && x.says.contains("its own padding")), "{w:#?}");
        assert!((way.unwrap().at.0 - a.0).abs() < 1.0, "{:?}\n{}", way.unwrap().at, way.unwrap().source);
    }

    #[test]
    fn the_rhythm_of_a_deck_is_read_in_a_fixed_order() {
        let src = "slide gap 30
  row gap 10
  row gap 50
  row gap 20 40 80
  row gap 70 60
";
        let seen: Vec<i64> = rhythm(src, "gap").into_iter().collect();
        assert_eq!(seen, [10, 20, 30, 40, 50, 60, 70, 80], "equal ways are offered in the same order every time");
    }

    #[test]
    fn a_slide_alone_keeps_its_lines_and_the_settings() {
        let src = "let a = 1\nslide\n  text \"one\"\n\nslide\n  text \"two\"\ndef f()\n  rect\n";
        assert_eq!(alone(src, 6), "let a = 1\n\n\n\nslide\n  text \"two\"\ndef f()\n  rect\n");
    }
}
