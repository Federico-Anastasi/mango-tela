//! Laid-out boxes to shapes and glyphs: fills, strokes, text lines, shadows, clipping.

use super::*;

/// Draws a laid-out element and what it holds as a tree of shapes and glyphs.
pub(super) struct Painter<'a> {
    pub(super) tree: &'a TaffyTree<usize>,
    pub(super) leaves: &'a [Leaf],
    pub(super) fs: &'a mut FontSystem,
    pub(super) faces: &'a HashMap<fontdb::ID, Face>,
    pub(super) diags: &'a mut Vec<Diagnostic>,
    pub(super) page: (f32, f32),
    /// How many of the elements being painted cut what they hold.
    pub(super) clipped: usize,
    /// The filled shapes drawn so far on the slide, in drawing order: what a text lies on.
    pub(super) covers: Vec<Cover>,
    /// The covers before this one are outside the frame being painted, a rotated or scaled element's own.
    pub(super) floor: usize,
    /// The colour that shows where no cover of this frame reaches, when it is known.
    pub(super) base: Option<Rgba>,
    /// The box that cuts what is drawn in this frame, as left, top, right, bottom.
    pub(super) clip: Option<[f32; 4]>,
    /// The pixels of the pictures a text was judged over, read once for the slide: the key is where the file is held.
    pub(super) pictures: Pictures,
}

pub(super) type Pictures = Rc<RefCell<HashMap<(usize, usize), Option<Arc<Bitmap>>>>>;

/// What fills a shape that a text may lie on.
enum Fill {
    Flat(Rgba),
    Gradient(Paint),
    /// A picture, drawn in the box `draw`, upside down when `turned`.
    Picture { data: Picture, draw: [f32; 4], turned: bool },
    /// A photograph that cannot be read, a shape with holes, or anything whose place on the page is not known.
    Unknown,
}

/// A shape that a text may lie on, in the frame of the element that holds it.
pub(super) struct Cover {
    own: [f32; 4],
    shown: [f32; 4],
    round: bool,
    fill: Fill,
    opacity: f32,
}

/// A picture as a small grid of pixels, red, green, blue and alpha, enough to tell what colour lies under a word.
pub(super) struct Bitmap {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Painter<'_> {
    pub(super) fn paint(&mut self, el: &Element, node: &LNode, origin: (f32, f32), alpha: f32) -> Node {
        let l = self.tree.layout(node.id).expect("a laid-out node");
        let (x, y) = (origin.0 + l.location.x, origin.1 + l.location.y);
        let (w, h) = (l.size.width, l.size.height);
        if let Some(Leaf::Scaled(inner, k)) = self.tree.get_node_context(node.id).map(|&i| &self.leaves[i]) {
            return self.scaled(inner, *k, (x, y, w, h), alpha);
        }
        let alpha = alpha * el.style.opacity.unwrap_or(1.0);
        let s = &el.style;
        let own = s.stroke.clone().map(|(paint, width)| Stroke { paint, width, dash: s.dash });
        let (floor, base, clip, covered) = (self.floor, self.base, self.clip, self.covers.len());
        let own_box = [x, y, x + w, y + h];
        let draw = match &el.kind {
            Kind::Image { size: (iw, ih), cover, .. } => {
                let scale = if *cover { (w / *iw as f32).max(h / *ih as f32) } else { (w / *iw as f32).min(h / *ih as f32) };
                let (dw, dh) = (*iw as f32 * scale, *ih as f32 * scale);
                Some((x + (w - dw) / 2.0, y + (h - dh) / 2.0, dw, dh))
            }
            _ => None,
        };
        let fill = s.fill.as_ref().map(|p| match p {
            Paint::Solid(c) => Fill::Flat(*c),
            gradient => Fill::Gradient(gradient.clone()),
        });
        let layers: Vec<Fill> = match &el.kind {
            Kind::Line | Kind::Space => Vec::new(),
            Kind::Arc { .. } => vec![Fill::Unknown],
            Kind::Poly { .. } => fill.map(|_| Fill::Unknown).into_iter().collect(),
            Kind::Image { data, .. } => {
                let (dx, dy, dw, dh) = draw.expect("an image has its drawn box");
                let turned = s.rotate.is_some_and(|a| a.rem_euclid(360.0) == 180.0);
                let picture = if s.rotate.is_none() || turned { Fill::Picture { data: data.clone(), draw: [dx, dy, dx + dw, dy + dh], turned } } else { Fill::Unknown };
                fill.into_iter().chain([picture]).collect()
            }
            _ => fill.into_iter().collect(),
        };
        let drawn = layers.len();
        let shown = clip.map_or(own_box, |c| [own_box[0].max(c[0]), own_box[1].max(c[1]), own_box[2].min(c[2]), own_box[3].min(c[3])]);
        self.covers.extend(layers.into_iter().map(|fill| Cover { own: own_box, shown, round: el.kind == Kind::Ellipse, fill, opacity: alpha }));
        // What a rotated element holds is laid out in its own frame: the page's shapes do not lie where it says.
        let framed = s.rotate.is_some() && !matches!(el.kind, Kind::Image { .. });
        if framed {
            self.base = self.behind(self.covers.len(), (x + w / 2.0, y + h / 2.0));
            self.covers[covered..].iter_mut().for_each(|c| c.fill = Fill::Unknown);
            self.floor = self.covers.len();
            self.clip = None;
        }
        if s.clip {
            self.clip = Some(self.clip.map_or(own_box, |c| [own_box[0].max(c[0]), own_box[1].max(c[1]), own_box[2].min(c[2]), own_box[3].min(c[3])]));
        }
        let mut items = Vec::new();
        let (mut block, mut list, mut table) = (None, None, None);
        match &el.kind {
            Kind::Text { .. } => {
                if s.fill.is_some() || s.stroke.is_some() {
                    items.push(Item::Rect { x, y, w, h, radius: s.radius, fill: s.fill.clone(), stroke: own.clone(), opacity: alpha });
                }
                let ctx = *self.tree.get_node_context(node.id).expect("a text node has its context");
                let Leaf::Text(text) = &self.leaves[ctx] else { unreachable!("a text element is measured as text") };
                // The text sits inside its padding.
                let p = &l.padding;
                let inner = (x + p.left, y + p.top, w - p.left - p.right, h - p.top - p.bottom);
                // The lines break at the width the layout measured them at, before its edges were rounded to whole
                // pixels: rounded, it depends on where the text sits, and a text moved by half a pixel could break
                // elsewhere.
                let room = self.tree.unrounded_layout(node.id).size.width - p.left - p.right;
                let paragraphs = self.text(&mut items, text, (inner.0, inner.1, room, inner.3), alpha, el);
                block = Some(TextBlock { inner, padding: [p.top, p.right, p.bottom, p.left], align: text.align, paragraphs });
                self.check_edges(x, y, w, h, el);
            }
            Kind::Ellipse => {
                items.push(Item::Ellipse { x, y, w, h, fill: s.fill.clone(), stroke: own.clone(), opacity: alpha });
            }
            Kind::Line => {
                let stroke = own.clone().unwrap_or(Stroke { paint: Paint::Solid(el.text.color), width: 2.0, dash: s.dash });
                let (x1, y1, x2, y2) = if w >= h { (x, y + h / 2.0, x + w, y + h / 2.0) } else { (x + w / 2.0, y, x + w / 2.0, y + h) };
                items.push(Item::Path { cmds: vec![Cmd::Move(x1, y1), Cmd::Line(x2, y2)], fill: None, stroke: Some(stroke), opacity: alpha, bbox: (x, y, w, h) });
            }
            Kind::Rect => {
                if s.fill.is_none() && s.stroke.is_none() {
                    self.diags.push(el.diagnostic("a rect with no fill and no stroke cannot be seen", true));
                }
                items.push(Item::Rect { x, y, w, h, radius: s.radius, fill: s.fill.clone(), stroke: own.clone(), opacity: alpha });
            }
            Kind::Poly { points, smooth, closed, area } => {
                let abs: Vec<(f32, f32)> = points.iter().map(|(px, py)| (x + px * w, y + py * h)).collect();
                let mut curve = vec![Cmd::Move(abs[0].0, abs[0].1)];
                curve.extend(segments(&abs, *smooth));
                let bbox = (x, y, w, h);
                // A poly with neither fill nor stroke is drawn as a line in the text colour.
                let stroke = if s.fill.is_none() && s.stroke.is_none() { Some(Stroke { paint: Paint::Solid(el.text.color), width: 4.0, dash: s.dash }) } else { own.clone() };
                if *area {
                    let (first, last) = (abs[0], abs[abs.len() - 1]);
                    let mut fill_path = curve.clone();
                    fill_path.extend([Cmd::Line(last.0, y + h), Cmd::Line(first.0, y + h), Cmd::Close]);
                    if s.fill.is_some() {
                        items.push(Item::Path { cmds: fill_path, fill: s.fill.clone(), stroke: None, opacity: alpha, bbox });
                    }
                    if s.stroke.is_some() || s.fill.is_none() {
                        items.push(Item::Path { cmds: curve, fill: None, stroke, opacity: alpha, bbox });
                    }
                } else {
                    if *closed {
                        curve.push(Cmd::Close);
                    }
                    let fill = if *closed { s.fill.clone() } else { None };
                    items.push(Item::Path { cmds: curve, fill, stroke: if *closed { own.clone() } else { stroke }, opacity: alpha, bbox });
                }
            }
            Kind::Image { path, data, .. } => {
                if w < 0.5 || h < 0.5 {
                    self.diags.push(el.diagnostic("this image has no room: give it w, h or grow", true));
                }
                let draw = draw.expect("an image has its drawn box");
                if s.fill.is_some() {
                    items.push(Item::Rect { x, y, w, h, radius: s.radius, fill: s.fill.clone(), stroke: None, opacity: alpha });
                }
                items.push(Item::Image { bbox: (x, y, w, h), draw, radius: s.radius, opacity: alpha, path: path.clone(), data: data.clone() });
                if s.stroke.is_some() {
                    items.push(Item::Rect { x, y, w, h, radius: s.radius, fill: None, stroke: own.clone(), opacity: alpha });
                }
            }
            Kind::Arc { from, to, thick } => {
                let fill = s.fill.clone().or(Some(Paint::Solid(el.text.color)));
                items.push(Item::Path { cmds: arc(x, y, w, h, *from, *to, *thick, s.radius.iter().any(|r| *r > 0.0)), fill, stroke: own.clone(), opacity: alpha, bbox: (x, y, w, h) });
            }
            _ => {
                if s.fill.is_some() || s.stroke.is_some() {
                    items.push(Item::Rect { x, y, w, h, radius: s.radius, fill: s.fill.clone(), stroke: own.clone(), opacity: alpha });
                }
            }
        }
        if s.dash.is_some() && !items.iter().any(|i| matches!(i, Item::Rect { stroke: Some(_), .. } | Item::Ellipse { stroke: Some(_), .. } | Item::Path { stroke: Some(_), .. })) {
            self.diags.push(el.diagnostic("dash cuts a stroke, and this has no stroke: give it one", true));
        }
        if matches!(el.kind, Kind::Rect | Kind::Ellipse | Kind::Arc { .. } | Kind::Poly { .. }) && (w < 0.5 || h < 0.5) && (s.fill.is_some() || s.stroke.is_some() || !matches!(el.kind, Kind::Rect)) {
            self.diags.push(el.diagnostic(format!("this {} has no {}: give it {}", el.kind.name(), if w < 0.5 { "width" } else { "height" }, if w < 0.5 { "w" } else { "h" }), true));
        }
        let mut shadow_info = None;
        if let Some((blur, dy, color)) = s.shadow {
            let mut layers = Vec::new();
            match &el.kind {
                Kind::Ellipse | Kind::Line | Kind::Poly { .. } | Kind::Arc { .. } => items.iter().for_each(|i| glow(&mut layers, i, blur, dy, color)),
                _ => shadow(&mut layers, x, y + dy, w, h, s.radius, blur, color, alpha),
            }
            shadow_info = Some(ShadowInfo { blur, dy, color, opacity: alpha, layers: layers.len() });
            items.splice(0..0, layers);
        }
        match &el.kind {
            Kind::List { marker, color } => list = Some(ListInfo { marker: marker.clone(), color: color.unwrap_or(el.text.color), gap: s.gap }),
            Kind::Table(_) => {
                if let taffy::DetailedLayoutInfo::Grid(grid) = self.tree.detailed_layout_info(node.id) {
                    let first = usize::from(grid.columns.negative_implicit_tracks);
                    let explicit = usize::from(grid.columns.explicit_tracks);
                    table = Some(TableInfo { columns: grid.columns.positions[first..first + explicit].iter().map(|c| (x + c.start, c.end - c.start)).collect() });
                }
            }
            _ => {}
        }
        let leaves = self.leaves;
        for &m in &node.markers {
            let ml = self.tree.layout(m).expect("a laid-out marker");
            let ctx = *self.tree.get_node_context(m).expect("a marker has its context");
            let Leaf::Text(mark) = &leaves[ctx] else { unreachable!("a marker is text") };
            self.text(&mut items, mark, (x + ml.location.x, y + ml.location.y, ml.size.width, ml.size.height), alpha, el);
        }
        // A table's row is a box in the table, and so are its cells.
        let inner = if node.cells_of_parent { origin } else { (x, y) };
        let mut children = Vec::new();
        self.clipped += usize::from(s.clip);
        for (child, cnode) in el.children.iter().zip(&node.children) {
            let origin = match child.style.anchor {
                // A plot's child on a data point: `place` says on which side of the point it sits.
                // The data fill the plot inside its padding, where its polys are drawn too.
                Some((fx, fy)) => {
                    let cl = self.tree.layout(cnode.id).expect("a laid-out node");
                    let p = &l.padding;
                    let (bx, by, bw, bh) = (x + p.left, y + p.top, w - p.left - p.right, h - p.top - p.bottom);
                    let (px, py, cw, ch) = (bx + fx * bw, by + fy * bh, cl.size.width, cl.size.height);
                    let end = child.style.anchor_end;
                    let left = match (end, child.style.place.0) {
                        (Some((ex, _)), _) if ex != fx => bx + fx.min(ex) * bw,
                        (_, Some(Arrange::Start)) => px - cw,
                        (_, Some(Arrange::End)) => px,
                        _ => px - cw / 2.0,
                    };
                    let top = match (end, child.style.place.1) {
                        (Some((_, ey)), _) if ey != fy => by + fy.min(ey) * bh,
                        (_, Some(Arrange::Start)) => py - ch,
                        (_, Some(Arrange::End)) => py,
                        _ => py - ch / 2.0,
                    };
                    (left - cl.location.x, top - cl.location.y)
                }
                None => inner,
            };
            let painted = self.paint(child, cnode, origin, alpha);
            // In the flow and not cut by a clip; what is placed with `at` or on a plot's data may stand out on purpose.
            if child.style.at.is_none() && child.style.anchor.is_none() && el.kind != Kind::Plot && self.clipped == 0 && !node.cells_of_parent {
                let p = &l.padding;
                let (cx, cy, cw, ch) = painted.bounds;
                let past = [
                    ("right", cx + cw - (x + w - p.right)),
                    ("bottom", cy + ch - (y + h - p.bottom)),
                    ("left", x + p.left - cx),
                    ("top", y + p.top - cy),
                ];
                if let Some((side, by)) = past.into_iter().filter(|(_, by)| *by > 1.0).max_by(|a, b| a.1.total_cmp(&b.1)) {
                    self.diags.push(child.diagnostic(format!("this {} goes {:.0} px past the {side} of its {}", child.kind.name(), by, el.kind.name()), true));
                }
            }
            children.push(painted);
        }
        self.clipped -= usize::from(s.clip);
        if framed {
            self.covers.truncate(covered + drawn);
        }
        (self.floor, self.base, self.clip) = (floor, base, clip);
        Node {
            kind: el.kind.name(),
            origin: el.origin.clone(),
            bounds: (x, y, w, h),
            rotate: s.rotate,
            clip: s.clip.then_some(s.radius),
            items,
            children,
            text: block,
            shadow: shadow_info,
            list,
            table,
        }
    }

    /// An element drawn `k` times as large into its box: laid out at its own size, painted, then scaled into place.
    fn scaled(&mut self, el: &Element, k: f32, (x, y, w, h): (f32, f32, f32, f32), alpha: f32) -> Node {
        let room = Size { width: AvailableSpace::Definite(w / k), height: AvailableSpace::Definite(h / k) };
        let laid = match lay_out(el, room, None, self.fs) {
            Ok(l) => l,
            Err(e) => {
                self.diags.push(el.diagnostic(format!("layout failed: {e}"), false));
                return Node { kind: el.kind.name(), origin: el.origin.clone(), bounds: (x, y, w, h), rotate: None, clip: None, items: Vec::new(), children: Vec::new(), text: None, shadow: None, list: None, table: None };
            }
        };
        // Inside, the slide's edges are unknown; they are checked on the scaled box by whoever holds it.
        let base = self.behind(self.covers.len(), (x + w / 2.0, y + h / 2.0));
        let mut inside = Painter { tree: &laid.tree, leaves: &laid.leaves, fs: self.fs, faces: self.faces, diags: self.diags, page: (f32::INFINITY, f32::INFINITY), clipped: self.clipped, covers: Vec::new(), floor: 0, base, clip: None, pictures: self.pictures.clone() };
        let mut node = inside.paint(el, &laid.root, (0.0, 0.0), alpha);
        node.scale(k, (x, y));
        if el.style.fill.is_some() {
            let b = [x, y, x + w, y + h];
            self.covers.push(Cover { own: b, shown: b, round: false, fill: Fill::Unknown, opacity: 1.0 });
        }
        node
    }

    /// Only text: shapes often bleed off the slide on purpose, and so does what a `clip` cuts.
    fn check_edges(&mut self, x: f32, y: f32, w: f32, h: f32, el: &Element) {
        if self.clipped != 0 {
            return;
        }
        let past = [("left", -x), ("top", -y), ("right", x + w - self.page.0), ("bottom", y + h - self.page.1)];
        if let Some((side, by)) = past.into_iter().filter(|(_, by)| *by > 0.5).max_by(|a, b| a.1.total_cmp(&b.1)) {
            let words = match &el.kind {
                Kind::Text { spans, .. } => format!(" \"{}\"", first_words(spans.iter().map(|s| s.text.as_str()).collect::<String>().as_str())),
                _ => String::new(),
            };
            self.diags.push(el.diagnostic(format!("this {}{words} goes {by:.0} px past the {side} edge of the slide", el.kind.name()), true));
        }
    }

    /// The colour shown at a point, from what is drawn at it before the text that is being painted: the last shape that
    /// reaches it, over what lies under that one when it lets the colour through. `None` when it is not known.
    fn behind(&self, upto: usize, (px, py): (f32, f32)) -> Option<Rgba> {
        for i in (self.floor..upto).rev() {
            let c = &self.covers[i];
            let s = c.shown;
            if px < s[0] || px > s[2] || py < s[1] || py > s[3] {
                continue;
            }
            if c.round {
                let (rx, ry) = ((c.own[2] - c.own[0]) / 2.0, (c.own[3] - c.own[1]) / 2.0);
                let (dx, dy) = (px - (c.own[0] + rx), py - (c.own[1] + ry));
                if (dx / rx.max(f32::EPSILON)).powi(2) + (dy / ry.max(f32::EPSILON)).powi(2) > 1.0 {
                    continue;
                }
            }
            let colour = match &c.fill {
                Fill::Flat(colour) => *colour,
                Fill::Gradient(paint) => paint_at(paint, c.own, (px, py)),
                Fill::Picture { data, draw, turned } => {
                    if px < draw[0] || px > draw[2] || py < draw[1] || py > draw[3] {
                        continue;
                    }
                    let key = (data.0.as_ptr() as usize, data.0.len());
                    let bitmap = self.pictures.borrow_mut().entry(key).or_insert_with(|| decode(&data.0)).clone()?;
                    let (u, v) = ((px - draw[0]) / (draw[2] - draw[0]).max(f32::EPSILON), (py - draw[1]) / (draw[3] - draw[1]).max(f32::EPSILON));
                    let (u, v) = if *turned { (1.0 - u, 1.0 - v) } else { (u, v) };
                    let (col, row) = (((u * bitmap.width as f32) as usize).min(bitmap.width - 1), ((v * bitmap.height as f32) as usize).min(bitmap.height - 1));
                    let at = (row * bitmap.width + col) * 4;
                    [bitmap.rgba[at], bitmap.rgba[at + 1], bitmap.rgba[at + 2], bitmap.rgba[at + 3]]
                }
                Fill::Unknown => return None,
            };
            let a = colour[3] as f32 / 255.0 * c.opacity;
            if a >= 0.999 {
                return Some([colour[0], colour[1], colour[2], 255]);
            }
            if a > 0.0 {
                return self.behind(i, (px, py)).map(|below| over([colour[0], colour[1], colour[2], (a * 255.0).round() as u8], below));
            }
        }
        self.base
    }

    /// Warns when the words do not stand out from what is behind them. The colour behind is read at a grid of points
    /// over where the words are, and the verdict is the worst tenth of them: a text half over a shape is judged on that
    /// half, a letter touching its edge is not. Points over a photo, or a shape with holes, are not judged.
    fn check_contrast(&mut self, node: &TextNode, (x, y, w, h): (f32, f32, f32, f32), alpha: f32, el: &Element) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let backs: Vec<Rgba> = [0.1, 0.3, 0.5, 0.7, 0.9]
            .into_iter()
            .flat_map(|fx| [0.25, 0.5, 0.75].into_iter().map(move |fy| (x + fx * w, y + fy * h)))
            .filter_map(|point| self.behind(self.covers.len(), point))
            .collect();
        let worst = node
            .spans
            .iter()
            .filter_map(|sp| {
                let color = [sp.style.color[0], sp.style.color[1], sp.style.color[2], (sp.style.color[3] as f32 * alpha).round() as u8];
                let mut seen: Vec<(f32, Rgba, Rgba)> = backs
                    .iter()
                    .map(|&back| {
                        let front = over(color, back);
                        (contrast(front, back), front, back)
                    })
                    .collect();
                seen.sort_by(|a, b| a.0.total_cmp(&b.0));
                seen.get(seen.len() / 10).map(|&(ratio, front, back)| (ratio, front, back, first_words(&sp.text)))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((ratio, front, back, words)) = worst
            && ratio < 3.0
        {
            let about = if words.is_empty() { String::new() } else { format!(" (the words \"{words}\")") };
            self.diags.push(el.diagnostic(
                format!("this text has too little contrast with its background, {} on {}, {ratio:.1}:1{about}; 3:1 or more reads: change the color of those words or of what is behind them", crate::svg::hex(front), crate::svg::hex(back)),
                true,
            ));
        }
    }

    /// Draws the words into `items` and returns them as paragraphs of lines.
    fn text(&mut self, items: &mut Vec<Item>, node: &TextNode, (x, y, w, h): (f32, f32, f32, f32), alpha: f32, el: &Element) -> Vec<Vec<TextLine>> {
        let (buf, broken) = lines(self.fs, node, Some(w));
        // Lines broken narrower than the box still align in the box.
        let slack = w - broken.unwrap_or(w);
        let x = x + match node.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => slack / 2.0,
            TextAlign::Right => slack,
        };
        let mut bottom: f32 = 0.0;
        let mut missing = String::new();
        let mut substituted = BTreeSet::new();
        let mut paragraphs: Vec<Vec<TextLine>> = Vec::new();
        let mut paragraph = None;
        for run in buf.layout_runs() {
            bottom = bottom.max(run.line_top + run.line_height);
            if paragraph != Some(run.line_i) {
                paragraph = Some(run.line_i);
                paragraphs.push(Vec::new());
            }
            let mut pieces: Vec<Piece> = Vec::new();
            // The span and the item of the text drawn just before, while nothing but its marks came since.
            let mut open: Option<(usize, usize)> = None;
            let mut i = 0;
            while i < run.glyphs.len() {
                let first = &run.glyphs[i];
                let mut j = i;
                while j < run.glyphs.len() && run.glyphs[j].metadata == first.metadata && run.glyphs[j].font_id == first.font_id {
                    j += 1;
                }
                let group = &run.glyphs[i..j];
                let span = &node.spans[first.metadata];
                for g in group.iter().filter(|g| g.glyph_id == 0) {
                    let c = &run.text[g.start..g.end];
                    if !c.trim().is_empty() && !missing.contains(c) {
                        missing.push_str(c);
                    }
                }
                // The nearest face stands in for a weight or a style the family does not have.
                let st = &span.style;
                if let Some(face) = self.faces.get(&first.font_id)
                    && face.family == st.font
                    && (face.weight != st.weight || face.italic != st.italic)
                {
                    let mut own: Vec<(bool, u16)> = self.faces.values().filter(|f| f.family == st.font).map(|f| (f.italic, f.weight)).collect();
                    own.sort_unstable();
                    let own: Vec<String> = own.into_iter().map(|(italic, weight)| format!("{weight}{}", if italic { " italic" } else { "" })).collect();
                    substituted.insert(format!(
                        "\"{}\" has no {} face: this text is drawn in {}; the family has only {}",
                        st.font,
                        face_name(st.weight, st.italic),
                        face_name(face.weight, face.italic),
                        own.join(", ")
                    ));
                }
                let start = group.iter().map(|g| g.start).min().unwrap_or(0);
                let end = group.iter().map(|g| g.end).max().unwrap_or(0);
                let text = run.text[start..end].to_string();
                let glyphs: Vec<Glyph> = group
                    .iter()
                    .map(|g| Glyph { id: g.glyph_id, x: x + g.x, advance: g.w, start: g.start - start, end: g.end - start })
                    .collect();
                // Under or through the words, not the spaces that end a line or a span.
                let face = self.faces.get(&first.font_id);
                let inked: Vec<&cosmic_text::LayoutGlyph> = group.iter().filter(|g| !run.text[g.start..g.end].trim().is_empty()).collect();
                let marks: Vec<Item> = [(span.style.underline, face.map(|f| (f.underline.0, f.underline.1))), (span.style.strike, face.map(|f| (-f.strike.0, f.strike.1)))]
                    .into_iter()
                    .filter_map(|(colour, metrics)| {
                        let (c, (depth, thick)) = (colour?, metrics?);
                        let (from, to) = (inked.first()?.x, inked.last().map(|g| g.x + g.w)?);
                        let thick = (thick * first.font_size).max(1.0);
                        Some(Item::Rect { x: x + from, y: y + run.line_y + depth * first.font_size, w: to - from, h: thick, radius: [0.0; 4], fill: Some(Paint::Solid(c.unwrap_or(span.style.color))), stroke: None, opacity: alpha })
                    })
                    .collect();
                pieces.push(Piece {
                    text: text.clone(),
                    face: first.font_id,
                    size: first.font_size,
                    color: span.style.color,
                    opacity: alpha,
                    underline: span.style.underline.map(|c| c.unwrap_or(span.style.color)),
                    strike: span.style.strike.map(|c| c.unwrap_or(span.style.color)),
                    tracking: span.style.tracking,
                    slide_number: span.slide_number,
                });
                // The slide's number is a piece of its own for the writers that set it as a field, but the same
                // style and face on either side of it is one run of text to draw.
                let joined = open.filter(|&(meta, at)| {
                    node.spans[meta].style == span.style && node.spans[meta].slide_number != span.slide_number && matches!(&items[at], Item::Text(t) if t.face == first.font_id)
                });
                open = None;
                if !text.trim().is_empty() {
                    if let Some((_, at)) = joined {
                        if let Item::Text(t) = &mut items[at] {
                            let shift = t.text.len();
                            t.glyphs.extend(glyphs.into_iter().map(|g| Glyph { start: g.start + shift, end: g.end + shift, ..g }));
                            t.text.push_str(&text);
                        }
                    } else {
                        items.push(Item::Text(TextRun {
                            x: x + first.x,
                            baseline: y + run.line_y,
                            size: first.font_size,
                            face: first.font_id,
                            color: span.style.color,
                            opacity: alpha,
                            text,
                            glyphs,
                        }));
                    }
                    open = Some((first.metadata, joined.map_or(items.len() - 1, |(_, at)| at)));
                }
                items.extend(marks);
                i = j;
            }
            while let Some(last) = pieces.last_mut() {
                last.text.truncate(last.text.trim_end().len());
                if !last.text.is_empty() {
                    break;
                }
                pieces.pop();
            }
            paragraphs.last_mut().expect("a paragraph was opened").push(TextLine { baseline: y + run.line_y, height: run.line_height, pieces });
        }
        if !missing.is_empty() {
            self.diags.push(el.diagnostic(format!("the built-in fonts cannot draw {missing}: it shows as an empty box"), true));
        }
        self.diags.extend(substituted.into_iter().map(|m| el.diagnostic(m, true)));
        if bottom > h + 1.0 {
            self.diags.push(el.diagnostic(format!("the text needs {:.0} px of height and has {:.0}: it spills out of its box", bottom, h), true));
        }
        // A title, by its size, whose last paragraph wraps onto one word; lines the author broke by hand are theirs,
        // unless one is too wide and wraps by itself.
        let titled = node.spans.first().is_some_and(|s| s.style.size >= 56.0 && !s.style.balance);
        let runs: Vec<_> = buf.layout_runs().collect();
        let wrapped = runs.len() > 1 && runs[runs.len() - 1].line_i == runs[runs.len() - 2].line_i;
        let last = runs.last().map(|r| r.text[r.glyphs.first().map_or(0, |g| g.start)..r.glyphs.last().map_or(0, |g| g.end)].trim().to_string());
        if titled && wrapped && last.as_ref().is_some_and(|l| !l.is_empty() && !l.contains(char::is_whitespace)) {
            let word = last.unwrap_or_default();
            let message = if runs[runs.len() - 1].line_i > 0 {
                format!("a line broken by hand is wider than the box and wraps, leaving \"{word}\" alone: make the text smaller, the box wider, or the line shorter")
            } else {
                format!("this text of {:.0} px, a title by its size, ends on one word, \"{word}\": write balance, or change the words", node.spans[0].style.size)
            };
            self.diags.push(el.diagnostic(message, true));
        }
        let widest = buf.layout_runs().map(|r| r.line_w).fold(0.0, f32::max);
        self.check_contrast(node, (x, y, widest, bottom), alpha, el);
        if widest > w + 1.0 && self.clipped == 0 {
            self.diags.push(el.diagnostic(format!("the text needs {:.0} px of width and has {:.0}: a word spills out of its box", widest, w), true));
        }
        paragraphs
    }
}

/// Where the layers of a shadow put their edge, in standard deviations from the edge of the shape: the quantiles of a
/// normal distribution, so that the layers stacked together fade like a Gaussian blur, half inside the edge and half
/// outside it. The blur is twice the deviation, as in CSS.
const SHADOW_STEPS: [f32; 16] = [1.8627, 1.318, 1.01, 0.7764, 0.5791, 0.4023, 0.2372, 0.0784, -0.0784, -0.2372, -0.4023, -0.5791, -0.7764, -1.01, -1.318, -1.8627];

/// The colour of the `k`-th layer drawn, counting from 0: drawn from the widest, the first `k + 1` layers together are
/// `k + 1` sixteenths as opaque as the shadow's colour, so the opacity follows the steps and all of them stacked give
/// the colour itself.
fn shadow_layer(color: Rgba, k: usize) -> Rgba {
    let step = color[3] as f32 / 255.0 / SHADOW_STEPS.len() as f32;
    let a = step / (1.0 - k as f32 * step);
    [color[0], color[1], color[2], (a * 255.0).round().clamp(1.0, 255.0) as u8]
}

/// A soft shadow as layers of rounded boxes, from wider than the box to narrower: the same drawing in the preview and
/// in the PDF.
#[allow(clippy::too_many_arguments)]
fn shadow(items: &mut Vec<Item>, x: f32, y: f32, w: f32, h: f32, radius: Corners, blur: f32, color: Rgba, alpha: f32) {
    for (k, d) in SHADOW_STEPS.map(|z| z * blur / 2.0).into_iter().enumerate() {
        if w + 2.0 * d <= 0.0 || h + 2.0 * d <= 0.0 {
            continue;
        }
        let c = shadow_layer(color, k);
        items.push(Item::Rect {
            x: x - d,
            y: y - d,
            w: w + 2.0 * d,
            h: h + 2.0 * d,
            radius: radius.map(|r| (r + d).max(0.0)),
            fill: Some(Paint::Solid(c)),
            stroke: None,
            opacity: alpha,
        });
    }
}

/// A shadow or a glow that follows a shape: layers of the same outline, from wider to narrower. A filled path cannot be
/// made narrower, so its layers stop at its own outline.
fn glow(layers: &mut Vec<Item>, item: &Item, blur: f32, dy: f32, color: Rgba) {
    for (k, d) in SHADOW_STEPS.map(|z| z * blur / 2.0).into_iter().enumerate() {
        let c = Paint::Solid(shadow_layer(color, k));
        let stroke_of = |s: &Option<Stroke>, d: f32| {
            let width = s.as_ref().map_or(0.0, |s| s.width) + 2.0 * d;
            (width > 0.0).then(|| Stroke { paint: c.clone(), width, dash: s.as_ref().and_then(|s| s.dash) })
        };
        match item {
            Item::Ellipse { x, y, w, h, fill: Some(_), stroke, opacity } => {
                let e = d + stroke.as_ref().map_or(0.0, |s| s.width / 2.0);
                if w + 2.0 * e > 0.0 && h + 2.0 * e > 0.0 {
                    layers.push(Item::Ellipse { x: x - e, y: y + dy - e, w: w + 2.0 * e, h: h + 2.0 * e, fill: Some(c.clone()), stroke: None, opacity: *opacity });
                }
            }
            Item::Ellipse { x, y, w, h, fill: None, stroke, opacity } => {
                if let Some(s) = stroke_of(stroke, d) {
                    layers.push(Item::Ellipse { x: *x, y: y + dy, w: *w, h: *h, fill: None, stroke: Some(s), opacity: *opacity });
                }
            }
            Item::Path { cmds, fill, stroke, opacity, bbox } => {
                let stroke = stroke_of(stroke, if fill.is_some() { d.max(0.0) } else { d });
                if fill.is_none() && stroke.is_none() {
                    continue;
                }
                let moved = cmds
                    .iter()
                    .map(|cmd| match *cmd {
                        Cmd::Move(x, y) => Cmd::Move(x, y + dy),
                        Cmd::Line(x, y) => Cmd::Line(x, y + dy),
                        Cmd::Cubic(a, b, c, d, e, f) => Cmd::Cubic(a, b + dy, c, d + dy, e, f + dy),
                        Cmd::Close => Cmd::Close,
                    })
                    .collect();
                layers.push(Item::Path { cmds: moved, fill: fill.as_ref().map(|_| c.clone()), stroke, opacity: *opacity, bbox: (bbox.0, bbox.1 + dy, bbox.2, bbox.3) });
            }
            _ => {}
        }
    }
}

/// The colour a paint has at a point of the box it is laid on, as the gradients are drawn: stops evenly spaced.
fn paint_at(paint: &Paint, b: [f32; 4], (px, py): (f32, f32)) -> Rgba {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let (stops, t) = match paint {
        Paint::Solid(c) => return *c,
        Paint::Linear { angle, stops } => {
            let (x1, y1, x2, y2) = crate::svg::gradient_line(*angle);
            let (ax, ay) = (b[0] + x1 * w, b[1] + y1 * h);
            let (dx, dy) = (b[0] + x2 * w - ax, b[1] + y2 * h - ay);
            (stops, ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy).max(f32::EPSILON))
        }
        Paint::Radial { stops } => {
            let (dx, dy) = ((px - b[0] - w / 2.0) / (w / 2.0).max(f32::EPSILON), (py - b[1] - h / 2.0) / (h / 2.0).max(f32::EPSILON));
            (stops, (dx * dx + dy * dy).sqrt())
        }
    };
    let at = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (at.floor() as usize).min(stops.len() - 2);
    let (a, b, f) = (stops[i], stops[i + 1], at - i as f32);
    [0, 1, 2, 3].map(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * f).round() as u8)
}

/// A PNG or a WebP as a small grid of pixels, read once for as long as the program runs: the same drawing sits under
/// the words of slide after slide, and a drag compiles the deck again. A JPEG, and a picture too large to read quickly,
/// are not read.
fn decode(data: &[u8]) -> Option<Arc<Bitmap>> {
    static READ: LazyLock<Mutex<HashMap<u64, Option<Arc<Bitmap>>>>> = LazyLock::new(Mutex::default);
    let key = {
        let mut hasher = std::hash::DefaultHasher::new();
        data.hash(&mut hasher);
        hasher.finish()
    };
    if let Some(read) = READ.lock().ok()?.get(&key) {
        return read.clone();
    }
    let read = pixels(data).map(Arc::new);
    let mut known = READ.lock().ok()?;
    if known.len() >= 128 {
        known.clear();
    }
    known.insert(key, read.clone());
    read
}

fn pixels(data: &[u8]) -> Option<Bitmap> {
    const MOST: usize = 16_000_000;
    const SIDE: usize = 512;
    let size = imagesize::blob_size(data).ok()?;
    if size.width * size.height > MOST {
        return None;
    }
    let cursor = std::io::Cursor::new(data);
    let (width, height, channels, raw) = match imagesize::image_type(data).ok()? {
        imagesize::ImageType::Png => {
            let mut decoder = png::Decoder::new(cursor);
            decoder.set_transformations(png::Transformations::normalize_to_color8());
            let mut reader = decoder.read_info().ok()?;
            let mut raw = vec![0; reader.output_buffer_size()?];
            let info = reader.next_frame(&mut raw).ok()?;
            let channels = match info.color_type {
                png::ColorType::Grayscale => 1,
                png::ColorType::GrayscaleAlpha => 2,
                png::ColorType::Rgb => 3,
                png::ColorType::Rgba => 4,
                png::ColorType::Indexed => return None,
            };
            (info.width as usize, info.height as usize, channels, raw)
        }
        imagesize::ImageType::Webp => {
            let mut decoder = image_webp::WebPDecoder::new(cursor).ok()?;
            let (width, height) = decoder.dimensions();
            let mut raw = vec![0; decoder.output_buffer_size()?];
            decoder.read_image(&mut raw).ok()?;
            (width as usize, height as usize, if decoder.has_alpha() { 4 } else { 3 }, raw)
        }
        _ => return None,
    };
    let step = width.max(height).div_ceil(SIDE);
    let (grid_w, grid_h) = (width.div_ceil(step), height.div_ceil(step));
    let rgba = (0..grid_h)
        .flat_map(|row| (0..grid_w).map(move |col| ((row * step + step / 2).min(height - 1) * width + (col * step + step / 2).min(width - 1)) * channels))
        .flat_map(|at| {
            let p = &raw[at..at + channels];
            match channels {
                1 => [p[0], p[0], p[0], 255],
                2 => [p[0], p[0], p[0], p[1]],
                3 => [p[0], p[1], p[2], 255],
                _ => [p[0], p[1], p[2], p[3]],
            }
        })
        .collect();
    Some(Bitmap { width: grid_w, height: grid_h, rgba })
}

/// A colour laid over an opaque one.
pub(crate) fn over(c: Rgba, bg: Rgba) -> Rgba {
    let a = c[3] as f32 / 255.0;
    let mix = |f: u8, b: u8| (f as f32 * a + b as f32 * (1.0 - a)).round() as u8;
    [mix(c[0], bg[0]), mix(c[1], bg[1]), mix(c[2], bg[2]), 255]
}

/// The contrast ratio of two colours, as the Web Content Accessibility Guidelines measure it.
pub(crate) fn contrast(a: Rgba, b: Rgba) -> f32 {
    let lum = |c: Rgba| {
        let ch = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The first words of a text, to say in a message which one it is about.
fn first_words(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let head = words.iter().take(6).copied().collect::<Vec<_>>().join(" ");
    if words.len() > 6 { format!("{head}…") } else { head }
}

fn face_name(weight: u16, italic: bool) -> String {
    format!("weight {weight}{}", if italic { " italic" } else { "" })
}
