//! Properties applied to text styles and to the style of an element, checked against where they are written.

use super::*;

impl Eval<'_> {
    /// Applies a property inherited by text.
    pub(super) fn text_prop(&self, t: &mut TextStyle, key: &str, vals: &[Value], line: usize) -> R<()> {
        match key {
            "size" => t.size = positive(&vals[0], line, "size")?,
            "color" => t.color = color(&vals[0], line)?,
            "font" => {
                let name = match &vals[0] {
                    Value::Str(s) | Value::Word(s) => s.clone(),
                    v => return Err(Diagnostic::new(line, format!("font takes a name in quotes, not {}", v.type_name()))),
                };
                if !self.families.iter().any(|f| f == &name) {
                    return Err(Diagnostic::new(line, format!("no font named \"{name}\": the fonts are {}", self.families.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(", "))));
                }
                t.font = name;
            }
            "weight" => {
                t.weight = match &vals[0] {
                    Value::Num(n) if (100.0..=900.0).contains(n) => *n as u16,
                    Value::Word(w) | Value::Str(w) => match w.as_str() {
                        "thin" => 100,
                        "light" => 300,
                        "regular" | "normal" => 400,
                        "medium" => 500,
                        "semibold" => 600,
                        "bold" => 700,
                        "extrabold" => 800,
                        "black" => 900,
                        _ => {
                            let typeface = if matches!(&vals[0], Value::Str(_)) { format!("; a typeface goes in `font`: font \"{w}\"") } else { String::new() };
                            return Err(Diagnostic::new(line, format!("`{w}` is not a weight: regular, medium, semibold, bold, extrabold, black, or 100 to 900{typeface}")));
                        }
                    },
                    v => return Err(Diagnostic::new(line, format!("weight takes a name or 100 to 900, not {}", v.type_name()))),
                }
            }
            "italic" => t.italic = true,
            "upper" => t.upper = true,
            "leading" => t.leading = positive(&vals[0], line, "leading")?,
            "tracking" => t.tracking = num(&vals[0], line, "tracking")? as f32,
            "balance" => t.balance = true,
            "figures" => {
                t.figures = Some(match word(&vals[0], line)?.as_str() {
                    "lining" => Figures::Lining,
                    "oldstyle" => Figures::Oldstyle,
                    "tabular" => Figures::Tabular,
                    w => return Err(Diagnostic::new(line, format!("figures are lining, oldstyle or tabular, not `{w}`"))),
                })
            }
            "accent" => t.accent = Some(color(&vals[0], line)?),
            "strike" => {
                t.strike = match vals.first() {
                    None => Some(None),
                    Some(Value::Word(w)) if w == "none" => None,
                    Some(v) => Some(Some(color(v, line)?)),
                }
            }
            "underline" => {
                t.underline = match vals.first() {
                    None => Some(None),
                    Some(Value::Word(w)) if w == "none" => None,
                    Some(v) => Some(Some(color(v, line)?)),
                }
            }
            _ => unreachable!("{key} is in the text group of the table but not handled"),
        }
        Ok(())
    }

    /// Size, place, arrangement and paint of an element of `kind`, inside the current parent.
    pub(super) fn layout_prop(&self, s: &mut Style, kind: &str, key: &str, vals: &[Value], line: usize) -> R<()> {
        match key {
            "gap" if kind == "table row" => return Err(Diagnostic::new(line, "the cells of a table are spaced by the gap of the table")),
            "padding" | "grow" | "shrink" | "place" | "at" | "w" | "min_w" | "max_w" | "ratio" if kind == "table row" => {
                return Err(Diagnostic::new(line, format!("a row of a table spans the table and is as tall as its cells: `{key}` goes on its cells, or on the table")));
            }
            "w" => s.w = Some(dim(&vals[0], line)?),
            "h" => s.h = Some(dim(&vals[0], line)?),
            "min_w" => s.min_w = Some(dim(&vals[0], line)?),
            "max_w" => s.max_w = Some(dim(&vals[0], line)?),
            "min_h" => s.min_h = Some(dim(&vals[0], line)?),
            "max_h" => s.max_h = Some(dim(&vals[0], line)?),
            "grow" => s.grow = Some(num(&vals[0], line, "grow")? as f32),
            "shrink" => s.shrink = Some(num(&vals[0], line, "shrink")? as f32),
            "ratio" => s.ratio = Some(positive(&vals[0], line, "ratio")?),
            "padding" => {
                let n = vals.iter().map(|v| num(v, line, "padding").map(|x| x as f32)).collect::<R<Vec<_>>>()?;
                s.padding = match n.as_slice() {
                    [a] => [*a; 4],
                    [v, h] => [*v, *h, *v, *h],
                    [t, h, b] => [*t, *h, *b, *h],
                    [t, r, b, l] => [*t, *r, *b, *l],
                    _ => unreachable!("arity is checked by the parser"),
                };
            }
            "at" => {
                s.at = Some((dim(&vals[0], line)?, dim(&vals[1], line)?));
                s.corner = match vals {
                    [_, _] => None,
                    [_, _, x, y] => Some((dim(x, line)?, dim(y, line)?)),
                    _ => return Err(Diagnostic::new(line, "at takes a point, x y, or in a plot two corners, x1 y1 x2 y2")),
                };
            }
            "place" => s.place = self.place(&word(&vals[0], line)?, line)?,
            "gap" => {
                let a = num(&vals[0], line, "gap")? as f32;
                let b = vals.get(1).map(|v| num(v, line, "gap")).transpose()?.map_or(a, |x| x as f32);
                s.gap = (a, b);
            }
            "align" => s.align = Some(arrangement(kind, true, &word(&vals[0], line)?, line)?),
            "valign" => s.valign = Some(arrangement(kind, false, &word(&vals[0], line)?, line)?),
            "flow" => {
                s.down = match word(&vals[0], line)?.as_str() {
                    "across" => false,
                    "down" => true,
                    w => return Err(Diagnostic::new(line, format!("a grid flows across or down, not `{w}`"))),
                }
            }
            "fill" => s.fill = if matches!(&vals[0], Value::Word(w) if w == "none") { None } else { Some(paint(&vals[0], line)?) },
            "stroke" if matches!(&vals[0], Value::Word(w) if w == "none") => s.stroke = None,
            "stroke" => {
                let c = paint(&vals[0], line)?;
                let w = vals.get(1).map(|v| positive(v, line, "the stroke width")).transpose()?.unwrap_or(2.0);
                s.stroke = Some((c, w));
            }
            "dash" => {
                let a = num(&vals[0], line, "dash")? as f32;
                let b = vals.get(1).map(|v| num(v, line, "dash")).transpose()?.map_or(a, |x| x as f32);
                if a < 0.0 || b <= 0.0 {
                    return Err(Diagnostic::new(line, "a dash is a length of 0 or more and a gap of more than 0: dash 8 6"));
                }
                s.dash = Some((a, b));
            }
            "radius" => {
                let n = vals.iter().map(|v| num(v, line, "radius").map(|x| x as f32)).collect::<R<Vec<_>>>()?;
                s.radius = match n.as_slice() {
                    [a] => [*a; 4],
                    [a, b] => [*a, *b, *a, *b],
                    [a, b, c] => [*a, *b, *c, *b],
                    [a, b, c, d] => [*a, *b, *c, *d],
                    _ => unreachable!("arity is checked by the parser"),
                };
            }
            "opacity" => {
                let o = num(&vals[0], line, "opacity")?;
                if !(0.0..=1.0).contains(&o) {
                    return Err(Diagnostic::new(line, "opacity goes from 0 to 1"));
                }
                s.opacity = Some(o as f32);
            }
            "rotate" => s.rotate = Some(num(&vals[0], line, "rotate")? as f32),
            "scale" => {
                let k = num(&vals[0], line, "scale")?;
                if k <= 0.0 {
                    return Err(Diagnostic::new(line, "scale is more than 0: 0.5 is half as large, 2 twice"));
                }
                s.scale = Some(k as f32);
            }
            "clip" => s.clip = true,
            "shadow" => {
                let blur = positive(&vals[0], line, "the shadow blur")?;
                let dy = vals.get(1).map(|v| num(v, line, "the shadow offset")).transpose()?.map_or(blur / 3.0, |n| n as f32);
                let c = vals.get(2).map(|v| color(v, line)).transpose()?.unwrap_or([0, 0, 0, 64]);
                s.shadow = Some((blur, dy, c));
            }
            _ => unreachable!("{key} is let onto elements by the table but not handled"),
        }
        Ok(())
    }

    /// `place` read against the parent: across a column, down a row, anywhere in a stack, around a point in a plot.
    fn place(&self, w: &str, line: usize) -> R<(Option<Arrange>, Option<Arrange>)> {
        use Arrange::*;
        let (h, v) = match w {
            "left" => (Some(Start), None),
            "right" => (Some(End), None),
            "top" => (None, Some(Start)),
            "bottom" => (None, Some(End)),
            "middle" => (None, Some(Center)),
            "center" => (Some(Center), Some(Center)),
            "top_left" => (Some(Start), Some(Start)),
            "top_right" => (Some(End), Some(Start)),
            "bottom_left" => (Some(Start), Some(End)),
            "bottom_right" => (Some(End), Some(End)),
            "stretch" => (Some(Stretch), Some(Stretch)),
            "fill" => return Err(Diagnostic::new(line, "to fill the parent, write `place stretch`")),
            _ => return Err(Diagnostic::new(line, format!("`{w}` is not a place: left, center, right, top, middle, bottom, top_left, top_right, bottom_left, bottom_right, stretch"))),
        };
        let parent = self.parents.last().map_or("deck", |p| p.kind);
        Ok(match parent {
            "column" | "slide" => {
                let h = h.ok_or_else(|| Diagnostic::new(line, format!("in a {parent} a child moves only sideways: place left, center, right or stretch")))?;
                (Some(h), None)
            }
            "row" => {
                let v = v.ok_or_else(|| Diagnostic::new(line, "in a row a child moves only up or down: place top, middle, bottom or stretch"))?;
                (None, Some(v))
            }
            "plot" if w == "stretch" => return Err(Diagnostic::new(line, "in a plot, place says on which side of its point an element sits")),
            // In a stack the axis `place` does not name keeps the stack's own `align` or `valign`.
            _ => (h, v),
        })
    }
}

fn dim(v: &Value, line: usize) -> R<Dim> {
    match v {
        Value::Num(n) => Ok(Dim::Px(*n as f32)),
        Value::Pct(p) => Ok(Dim::Pct(*p as f32)),
        Value::Word(w) if w == "auto" => Ok(Dim::Auto),
        _ => Err(Diagnostic::new(line, format!("a size is a number, a percentage or auto, not {}", v.type_name()))),
    }
}

/// `align` (across, `horizontal`) or `valign` (down) on an element of `kind`, checked against what that direction allows.
fn arrangement(kind: &str, horizontal: bool, w: &str, line: usize) -> R<Arrange> {
    use Arrange::*;
    let a = match (horizontal, w) {
        (true, "left") | (false, "top") => Start,
        (true, "right") | (false, "bottom") => End,
        (_, "center") | (false, "middle") => Center,
        (_, "stretch") => Stretch,
        (_, "between") => Between,
        (_, "around") => Around,
        (_, "evenly") => Evenly,
        (true, _) => return Err(Diagnostic::new(line, format!("`{w}` is not an align: left, center, right, stretch, between, around, evenly"))),
        (false, _) => return Err(Diagnostic::new(line, format!("`{w}` is not a valign: top, middle, bottom, stretch, between, around, evenly"))),
    };
    // Along the direction children follow one another they can be spread; across it they can be stretched.
    let along = match kind {
        "row" => horizontal,
        "column" | "slide" => !horizontal,
        _ => false,
    };
    let spread = matches!(a, Between | Around | Evenly);
    if spread && !along {
        return Err(Diagnostic::new(line, format!("`{w}` spreads children along a row or down a column; here they can be {}", if horizontal { "left, center, right or stretch" } else { "top, middle, bottom or stretch" })));
    }
    if a == Stretch && along {
        return Err(Diagnostic::new(line, "children stretch across, not along: give them grow to fill the length"));
    }
    Ok(a)
}
