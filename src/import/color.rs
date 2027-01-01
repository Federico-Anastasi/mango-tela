//! Colours as DrawingML describes them: a base colour and the transforms applied to it in order.

use roxmltree::Node;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    /// 0 transparent to 1 opaque.
    pub a: f64,
}

impl Color {
    pub const BLACK: Color = Color { r: 0, g: 0, b: 0, a: 1.0 };
    pub const WHITE: Color = Color { r: 255, g: 255, b: 255, a: 1.0 };

    pub fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color { r, g, b, a: 1.0 }
    }

    pub fn parse(hex: &str) -> Option<Color> {
        let v = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6)?;
        Some(Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }

    /// `#RRGGBB`, or `#RRGGBBAA` when not opaque.
    pub fn hex(&self) -> String {
        if self.a >= 0.995 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, (self.a * 255.0).round() as u8)
        }
    }

    pub fn with_alpha(self, a: f64) -> Color {
        Color { a: (self.a * a).clamp(0.0, 1.0), ..self }
    }

    /// Relative luminance in 0..1, for choosing between a light and a dark text colour.
    pub fn luma(&self) -> f64 {
        (0.2126 * self.r as f64 + 0.7152 * self.g as f64 + 0.0722 * self.b as f64) / 255.0
    }

    pub fn mix(self, other: Color, t: f64) -> Color {
        let m = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * t).round() as u8;
        Color { r: m(self.r, other.r), g: m(self.g, other.g), b: m(self.b, other.b), a: self.a + (other.a - self.a) * t }
    }
}

fn in_linear_light(c: Color, f: impl Fn(f64) -> f64) -> Color {
    let to_linear = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    let from_linear = |l: f64| {
        let l = l.clamp(0.0, 1.0);
        let s = if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0).round() as u8
    };
    Color { r: from_linear(f(to_linear(c.r))), g: from_linear(f(to_linear(c.g))), b: from_linear(f(to_linear(c.b))), a: c.a }
}

fn to_hsl(c: Color) -> (f64, f64, f64) {
    let (r, g, b) = (c.r as f64 / 255.0, c.g as f64 / 255.0, c.b as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn from_hsl(h: f64, s: f64, l: f64, a: f64) -> Color {
    let h = h.rem_euclid(360.0) / 360.0;
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let channel = |t: f64| {
        let t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0).round() as u8
    };
    Color { r: channel(h + 1.0 / 3.0), g: channel(h), b: channel(h - 1.0 / 3.0), a }
}

/// Applies a transform element such as `lumMod` to `c`. Returns false for one that is not understood.
fn transform(c: &mut Color, t: Node) -> bool {
    let v = t.attribute("val").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) / 100_000.0;
    let hsl = |c: &Color| to_hsl(*c);
    match t.tag_name().name() {
        "alpha" => c.a = v.clamp(0.0, 1.0),
        "alphaMod" => c.a = (c.a * v).clamp(0.0, 1.0),
        "alphaOff" => c.a = (c.a + v).clamp(0.0, 1.0),
        "lumMod" => {
            let (h, s, l) = hsl(c);
            *c = from_hsl(h, s, l * v, c.a);
        }
        "lumOff" => {
            let (h, s, l) = hsl(c);
            *c = from_hsl(h, s, l + v, c.a);
        }
        "lum" => {
            let (h, s, _) = hsl(c);
            *c = from_hsl(h, s, v, c.a);
        }
        "satMod" => {
            let (h, s, l) = hsl(c);
            *c = from_hsl(h, s * v, l, c.a);
        }
        "satOff" => {
            let (h, s, l) = hsl(c);
            *c = from_hsl(h, s + v, l, c.a);
        }
        "sat" => {
            let (h, _, l) = hsl(c);
            *c = from_hsl(h, v, l, c.a);
        }
        "hueOff" => {
            let (h, s, l) = hsl(c);
            *c = from_hsl(h + v * 360.0, s, l, c.a);
        }
        "hueMod" => {
            let (h, s, l) = hsl(c);
            *c = from_hsl(h * v, s, l, c.a);
        }
        "hue" => {
            let (_, s, l) = hsl(c);
            *c = from_hsl(v * 360.0, s, l, c.a);
        }
        // PowerPoint lightens and darkens in linear light, not on the stored values.
        "tint" => *c = in_linear_light(*c, |l| l * v + (1.0 - v)),
        "shade" => *c = in_linear_light(*c, |l| l * v),
        "comp" => {
            let (h, s, l) = hsl(c);
            *c = from_hsl(h + 180.0, s, l, c.a);
        }
        "inv" => *c = Color { r: 255 - c.r, g: 255 - c.g, b: 255 - c.b, a: c.a },
        "gray" => {
            let y = (c.luma() * 255.0).round() as u8;
            *c = Color { r: y, g: y, b: y, a: c.a };
        }
        "gamma" | "invGamma" => {}
        _ => return false,
    }
    true
}

fn preset(name: &str) -> Option<Color> {
    let hex = match name {
        "black" => "000000",
        "white" => "FFFFFF",
        "red" => "FF0000",
        "green" => "008000",
        "blue" => "0000FF",
        "yellow" => "FFFF00",
        "gray" | "grey" => "808080",
        "orange" => "FFA500",
        "purple" => "800080",
        "cyan" => "00FFFF",
        "magenta" => "FF00FF",
        "lime" => "00FF00",
        "navy" => "000080",
        "maroon" => "800000",
        "silver" => "C0C0C0",
        "teal" => "008080",
        "brown" => "A52A2A",
        "pink" => "FFC0CB",
        "gold" => "FFD700",
        "darkBlue" => "00008B",
        "darkRed" => "8B0000",
        "darkGreen" => "006400",
        "lightGray" | "lightGrey" => "D3D3D3",
        "darkGray" | "darkGrey" => "A9A9A9",
        "dkGray" | "dkGrey" => "A9A9A9",
        "ltGray" | "ltGrey" => "D3D3D3",
        _ => return None,
    };
    Color::parse(hex)
}

/// The colour a `a:srgbClr`, `a:schemeClr`, `a:sysClr`, `a:prstClr`, `a:hslClr` or `a:scrgbClr` element describes, with
/// its transforms. `scheme` resolves a scheme name (`accent1`, `tx1`) to a colour; `placeholder` is `phClr`.
/// The second value is the names of transforms that were not understood.
pub fn resolve(el: Node, scheme: &dyn Fn(&str) -> Option<Color>, placeholder: Option<Color>) -> Option<(Color, Vec<String>)> {
    let attr = |n: &str| el.attribute(n);
    let mut c = match el.tag_name().name() {
        "srgbClr" => Color::parse(attr("val")?)?,
        "sysClr" => attr("lastClr").and_then(Color::parse).or_else(|| match attr("val")? {
            "window" => Some(Color::WHITE),
            "windowText" => Some(Color::BLACK),
            _ => None,
        })?,
        "schemeClr" => match attr("val")? {
            "phClr" => placeholder?,
            name => scheme(name)?,
        },
        "prstClr" => preset(attr("val")?)?,
        "hslClr" => {
            let n = |k: &str| attr(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
            from_hsl(n("hue") / 60_000.0, n("sat") / 100_000.0, n("lum") / 100_000.0, 1.0)
        }
        "scrgbClr" => {
            let n = |k: &str| (attr(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) / 100_000.0 * 255.0).round().clamp(0.0, 255.0) as u8;
            Color::rgb(n("r"), n("g"), n("b"))
        }
        _ => return None,
    };
    let mut unknown = Vec::new();
    for t in el.children().filter(Node::is_element) {
        if !transform(&mut c, t) {
            unknown.push(t.tag_name().name().to_string());
        }
    }
    Some((c, unknown))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(xml: &str) -> Color {
        let doc = roxmltree::Document::parse(xml).unwrap();
        let scheme = |n: &str| (n == "accent1").then(|| Color::parse("4F81BD").unwrap());
        resolve(doc.root_element(), &scheme, None).unwrap().0
    }

    #[test]
    fn tint_moves_toward_white_as_powerpoint_does() {
        assert_eq!(color(r#"<schemeClr val="accent1"><tint val="20000"/></schemeClr>"#).hex(), "#E9EDF4");
    }

    #[test]
    fn luminance_modulation_keeps_the_hue() {
        assert_eq!(color(r#"<srgbClr val="FF0000"><lumMod val="50000"/></srgbClr>"#).hex(), "#800000");
        assert_eq!(color(r#"<srgbClr val="000000"><lumOff val="50000"/></srgbClr>"#).hex(), "#808080");
    }

    #[test]
    fn alpha_is_kept_apart_from_the_colour() {
        assert_eq!(color(r#"<srgbClr val="102030"><alpha val="50000"/></srgbClr>"#).hex(), "#10203080");
    }
}
