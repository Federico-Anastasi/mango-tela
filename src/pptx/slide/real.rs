//! Lists and tables as the objects PowerPoint has for them: bulleted paragraphs in one text box, and a table.

use std::fmt::Write as _;

use super::text::{self, baseline_in_line, Bullet, Format};
use super::{background, esc, fill, Slide};
use crate::eval::{Marker, Paint, TextAlign};
use crate::layout::{Item, ListInfo, Node, Stroke, TextRun};
use crate::pptx::emu;

/// Whether a text is only words: no fill, outline, shadow, turn or cut, and its lines start at its left.
fn plain(n: &Node) -> bool {
    n.text.as_ref().is_some_and(|b| b.align == TextAlign::Left) && n.rotate.is_none() && n.clip.is_none() && n.shadow.is_none() && background(n, 0).is_none()
}

/// A list whose items are plain texts or lists of the same kind, with markers PowerPoint has.
pub(super) fn list_fits(n: &Node) -> bool {
    let Some(info) = &n.list else { return false };
    let marker = match &info.marker {
        Marker::Text(t) => t.chars().count() == 1,
        Marker::Number | Marker::None => true,
    };
    marker && n.rotate.is_none() && n.clip.is_none() && n.shadow.is_none() && n.items.iter().all(|i| matches!(i, Item::Text(_))) && n.children.iter().all(|c| if c.list.is_some() { list_fits(c) } else { plain(c) })
}

/// An item of a list, with the marker the layout drew before it, and how deep it is.
struct Entry<'a> {
    depth: usize,
    node: &'a Node,
    marker: Option<&'a TextRun>,
    info: &'a ListInfo,
}

fn entries<'a>(list: &'a Node, depth: usize, out: &mut Vec<Entry<'a>>) {
    let info = list.list.as_ref().expect("a list");
    let marks: Vec<&TextRun> = list.items.iter().filter_map(|i| if let Item::Text(t) = i { Some(t) } else { None }).collect();
    for child in &list.children {
        if child.list.is_some() {
            entries(child, depth + 1, out);
            continue;
        }
        let first = child.text.as_ref().and_then(|b| b.paragraphs.first()).and_then(|p| p.first()).map(|l| l.baseline);
        // The marker shares the first baseline of its item.
        let marker = first.and_then(|b| marks.iter().find(|m| (m.baseline - b).abs() < 1.0).copied());
        out.push(Entry { depth, node: child, marker, info });
    }
}

/// A table whose rows hold plain texts, empty cells or texts on a flat fill, between rules.
pub(super) fn table_fits(n: &Node) -> bool {
    let cell = |c: &Node| {
        let flat = background(c, 0).is_none_or(|i| matches!(i, Item::Rect { radius, fill: Some(_), stroke: None, opacity, .. } if radius.iter().all(|r| *r == 0.0) && *opacity >= 1.0));
        (c.kind == "space" && c.items.is_empty()) || (c.text.is_some() && c.rotate.is_none() && c.clip.is_none() && c.shadow.is_none() && flat)
    };
    n.table.is_some()
        && n.rotate.is_none()
        && n.clip.is_none()
        && n.shadow.is_none()
        && n.items.is_empty()
        && n.children.iter().any(|c| c.kind == "row")
        && n.children.iter().all(|c| match c.kind {
            "row" => c.rotate.is_none() && c.clip.is_none() && c.children.iter().all(cell),
            "line" => c.items.iter().any(|i| matches!(i, Item::Path { stroke: Some(_), .. })),
            kind => kind == "space",
        })
}

impl Slide<'_, '_> {
    /// A list as one text box: a paragraph for each line of each item, a level deeper for each list inside a list, every
    /// paragraph where the layout put it. A marker hangs where the layout drew it; the gap between items is the room
    /// above a paragraph.
    pub(super) fn real_list(&mut self, n: &Node) {
        let mut all = Vec::new();
        entries(n, 0, &mut all);
        let mut said = Vec::new();
        let mut body = String::new();
        let mut before_baseline: Option<f32> = None;
        let mut first = None;
        let plain_size = all.iter().filter_map(|e| e.node.text.as_ref()).flat_map(|b| b.paragraphs.iter().flatten()).flat_map(|l| &l.pieces).next().map_or(32.0, |p| p.size);
        for e in &all {
            let block = e.node.text.as_ref().expect("a plain text");
            let text_x = block.inner.0;
            for (k, lines) in block.paragraphs.iter().enumerate() {
                let height = lines.iter().map(|l| l.height).fold(0.0, f32::max);
                let baseline = lines[0].baseline;
                first.get_or_insert((baseline, height, lines[0].pieces.first().map_or(plain_size, |p| p.size)));
                let marker = e.marker.filter(|_| k == 0);
                let bullet = match (&e.info.marker, marker) {
                    (Marker::Text(t), Some(m)) => Bullet::Char { text: t.clone(), color: m.color, opacity: m.opacity, face: self.faces.name(m.face, &mut said) },
                    (Marker::Number, Some(m)) => Bullet::Number { color: m.color, opacity: m.opacity, face: self.faces.name(m.face, &mut said) },
                    _ => Bullet::None,
                };
                let format = Format {
                    margin: text_x - n.bounds.0,
                    hang: marker.map_or(0.0, |m| (text_x - m.x).max(0.0)),
                    level: e.depth,
                    before: before_baseline.map_or(0.0, |b| (baseline - b - height).max(0.0)),
                    bullet,
                };
                body.push_str(&text::paragraph(lines, TextAlign::Left, self.opts.reflow, plain_size, &format, self.faces, &mut said));
                before_baseline = lines.last().map(|l| l.baseline);
            }
        }
        said.into_iter().for_each(|m| self.warn(n, m));
        let (x, mut y, mut w, mut h) = n.bounds;
        let (baseline, height, size) = first.unwrap_or((y, plain_size * 1.25, plain_size));
        let mut inset = baseline - y - baseline_in_line(height, size);
        if inset < 0.0 {
            y += inset;
            h -= inset;
            inset = 0.0;
        }
        if self.opts.reflow {
            w += 0.03 * w;
        }
        let wrap = if self.opts.reflow { "square" } else { "none" };
        let body = format!(r#"<p:txBody><a:bodyPr wrap="{wrap}" lIns="0" tIns="{}" rIns="0" bIns="0" rtlCol="0" anchor="t"><a:noAutofit/></a:bodyPr><a:lstStyle/>{body}</p:txBody>"#, emu(inset));
        self.shape(n, super::Look { geometry: super::rounded(0.0, 0.0, [0.0; 4]), bounds: (x, y, w, h), paint: None, stroke: None, opacity: 1.0, effect: "", body: Some((&body, true)) });
    }

    /// A table as a table: the columns where the layout put them, a row for each row with the rules between rows as the
    /// borders of the cells, every cell's words where the layout put them.
    pub(super) fn real_table(&mut self, n: &Node) {
        let info = n.table.as_ref().expect("a table");
        let rows: Vec<&Node> = n.children.iter().filter(|c| c.kind == "row").collect();
        let mut top: Vec<Option<Stroke>> = vec![None; rows.len()];
        let mut bottom = top.clone();
        let (mut seen, mut pending) = (0, None);
        for c in &n.children {
            match c.kind {
                "row" => {
                    top[seen] = pending.take();
                    seen += 1;
                }
                "line" => {
                    let rule = c.items.iter().find_map(|i| if let Item::Path { stroke: Some(s), .. } = i { Some(s.clone()) } else { None });
                    if seen > 0 {
                        bottom[seen - 1] = rule.clone();
                    }
                    pending = rule;
                }
                _ => {}
            }
        }
        // A row runs to the middle of the room between it and the next, where a rule between them is.
        let mut starts = vec![n.bounds.1];
        starts.extend(rows.windows(2).map(|r| (r[0].bounds.1 + r[0].bounds.3 + r[1].bounds.1) / 2.0));
        starts.push(n.bounds.1 + n.bounds.3);
        let mut said = Vec::new();
        let mut out = String::from("<a:tblGrid>");
        for (_, w) in &info.columns {
            let _ = write!(out, r#"<a:gridCol w="{}"/>"#, emu(*w));
        }
        out.push_str("</a:tblGrid>");
        let mut height = 0;
        for (i, row) in rows.iter().enumerate() {
            let (start, end) = (starts[i], starts[i + 1]);
            height += emu(end - start);
            let _ = write!(out, r#"<a:tr h="{}">"#, emu(end - start));
            let row_fill = row.items.iter().find_map(|it| if let Item::Rect { fill: Some(f), opacity, .. } = it { Some((f, *opacity)) } else { None });
            if row.items.iter().any(|it| matches!(it, Item::Rect { stroke, radius, .. } if stroke.is_some() || radius.iter().any(|r| *r > 0.0))) {
                self.warn(row, String::from("a row's outline and rounded corners are not written: a PowerPoint table has none"));
            }
            let mut cells: Vec<Option<&Node>> = vec![None; info.columns.len()];
            for c in &row.children {
                let mid = c.bounds.0 + c.bounds.2 / 2.0;
                if let Some(col) = info.columns.iter().position(|(x, w)| mid >= *x && mid < x + w) {
                    cells[col] = Some(c);
                }
            }
            for (col, cell) in cells.iter().enumerate() {
                let (cx, cw) = info.columns[col];
                out.push_str(&self.table_cell(*cell, (cx, cw), start, row_fill, (top[i].as_ref(), bottom[i].as_ref()), &mut said));
            }
            out.push_str("</a:tr>");
        }
        said.into_iter().for_each(|m| self.warn(n, m));
        let id = self.id();
        let name = esc(&Self::name(n));
        let width: i64 = info.columns.iter().map(|(_, w)| emu(*w)).sum();
        let _ = write!(
            self.out,
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="{name}"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="{}" y="{}"/><a:ext cx="{width}" cy="{height}"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/>{out}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
            emu(n.bounds.0),
            emu(n.bounds.1)
        );
    }

    /// One cell: its words in a text body whose margins put them where the layout has them, its fill, its borders.
    fn table_cell(&mut self, cell: Option<&Node>, (col_x, col_w): (f32, f32), row_top: f32, row_fill: Option<(&Paint, f32)>, (top, bottom): (Option<&Stroke>, Option<&Stroke>), said: &mut Vec<String>) -> String {
        let block = cell.and_then(|c| c.text.as_ref());
        let own_fill = cell.and_then(|c| background(c, 0)).and_then(|i| if let Item::Rect { fill: Some(f), opacity, .. } = i { Some((f, *opacity)) } else { None });
        let (body, margins) = match block {
            Some(b) => {
                let plain_size = b.paragraphs.iter().flatten().flat_map(|l| &l.pieces).next().map_or(32.0, |p| p.size);
                let paragraphs: String = b.paragraphs.iter().map(|lines| text::paragraph(lines, b.align, self.opts.reflow, plain_size, &Format::plain(), self.faces, said)).collect();
                let first = b.paragraphs.first().and_then(|p| p.first());
                let (height, size) = first.map_or((plain_size * 1.25, plain_size), |l| (b.paragraphs[0].iter().map(|l| l.height).fold(0.0, f32::max), l.pieces.first().map_or(plain_size, |p| p.size)));
                let margin_top = first.map_or(0.0, |l| l.baseline - row_top - baseline_in_line(height, size)).max(0.0);
                let margin_left = (b.inner.0 - col_x).max(0.0);
                let margin_right = (col_x + col_w - (b.inner.0 + b.inner.2)).max(0.0);
                (paragraphs, (margin_left, margin_right, margin_top))
            }
            // The smallest size there is, so that an empty cell does not make its row taller.
            None => (String::from(r#"<a:p><a:endParaRPr lang="en-US" sz="100"/></a:p>"#), (0.0, 0.0, 0.0)),
        };
        let border = |tag: &str, stroke: Option<&Stroke>| match stroke {
            Some(s) => format!(r#"<a:{tag} w="{}" cap="flat">{}</a:{tag}>"#, emu(s.width), fill(Some(&s.paint), (1.0, 1.0), 1.0)),
            None => format!(r#"<a:{tag} w="0"><a:noFill/></a:{tag}>"#),
        };
        let (paint, opacity) = own_fill.or(row_fill).map_or((None, 1.0), |(p, o)| (Some(p), o));
        format!(
            r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>{body}</a:txBody><a:tcPr marL="{}" marR="{}" marT="{}" marB="0" anchor="t">{}{}{}{}{}</a:tcPr></a:tc>"#,
            emu(margins.0),
            emu(margins.1),
            emu(margins.2),
            border("lnL", None),
            border("lnR", None),
            border("lnT", top),
            border("lnB", bottom),
            fill(paint, (1.0, 1.0), opacity)
        )
    }
}
