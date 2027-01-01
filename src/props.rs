//! The one description of Tela's elements and properties: the parser, the evaluator, the error messages and the
//! reference printed by `tela reference` all read it from here.

pub struct ElementDef {
    pub name: &'static str,
    /// Values written before the properties.
    pub args: usize,
    pub holds: bool,
    pub doc: &'static str,
}

pub const ELEMENTS: &[ElementDef] = &[
    ElementDef { name: "slide", args: 0, holds: true, doc: "a page: a column as large as the page" },
    ElementDef { name: "column", args: 0, holds: true, doc: "children one under the other" },
    ElementDef { name: "row", args: 0, holds: true, doc: "children side by side" },
    ElementDef { name: "stack", args: 0, holds: true, doc: "children on top of each other; each one sits where its `place` says" },
    ElementDef { name: "grid", args: 1, holds: true, doc: "`grid 3` or `grid [2, 1, 1]`: columns, equal or by weight; children fill them in order" },
    ElementDef { name: "list", args: 0, holds: true, doc: "children one under the other, each after a marker (`marker`); a list inside a list sits one step in, without a marker of its own" },
    ElementDef { name: "table", args: 1, holds: true, doc: "`table [2, 1, 1]`: columns by weight; each `row` inside is a row whose children are its cells, lined up with the cells of the other rows; anything else (a `line`) spans the table" },
    ElementDef { name: "plot", args: 0, holds: true, doc: "a stack with data coordinates (`xrange`, `yrange`): inside it `at` takes data values and `poly` takes data points" },
    ElementDef { name: "text", args: 1, holds: true, doc: "`text \"…\"`: a paragraph; `*word*` takes the accent colour, `**word**` is bold; `span` lines inside add styled pieces" },
    ElementDef { name: "span", args: 1, holds: false, doc: "`span \"…\"` inside a text: a piece with its own text style" },
    ElementDef { name: "rect", args: 0, holds: false, doc: "a rectangle" },
    ElementDef { name: "ellipse", args: 0, holds: false, doc: "an ellipse filling its box" },
    ElementDef { name: "line", args: 0, holds: false, doc: "a straight rule across its box, horizontal or vertical by its shape" },
    ElementDef { name: "poly", args: 1, holds: false, doc: "`poly [[x, y], …]`: a line through points, 0,0 top left to 1,1 bottom right of its box (data values in a plot)" },
    ElementDef { name: "arc", args: 0, holds: false, doc: "a wedge, or with `thick` a ring, from `from` to `to` degrees clockwise from the top" },
    ElementDef { name: "space", args: 0, holds: false, doc: "empty space that grows" },
    ElementDef { name: "notes", args: 1, holds: false, doc: "`notes \"…\"` inside a slide: what the speaker says over it, shown in the presenter view and in the PDF with notes, never on the slide; several are paragraphs in order" },
    ElementDef { name: "image", args: 1, holds: false, doc: "`image \"photo.jpg\"`: a PNG, JPEG or WebP file next to the deck; without both `w` and `h` it keeps its proportions" },
];

pub const CONTAINERS: &[&str] = &["slide", "column", "row", "stack", "grid", "plot", "list", "table"];

pub fn element(name: &str) -> Option<&'static ElementDef> {
    ELEMENTS.iter().find(|e| e.name == name)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Group {
    /// Inherited by everything inside, down to the text.
    Text,
    Size,
    Arrange,
    Paint,
    Deck,
    Poly,
    Arc,
    Plot,
    Image,
    List,
}

pub struct PropDef {
    pub name: &'static str,
    pub min: usize,
    pub max: usize,
    pub group: Group,
    /// Where the property may be written: element names, `*` for every element, `deck`, `span`.
    pub on: &'static [&'static str],
    pub values: &'static str,
    pub doc: &'static str,
}

const TEXT_ON: &[&str] = &["*", "deck", "span"];
const ANY: &[&str] = &["*"];

pub const PROPS: &[PropDef] = &[
    PropDef { name: "font", min: 1, max: 1, group: Group::Text, on: TEXT_ON, values: "\"Inter\" | \"Archivo\" | \"Space Grotesk\" | \"Fraunces\" | \"Instrument Serif\" | \"JetBrains Mono\" | a family brought with `use \"font.ttf\"`", doc: "typeface" },
    PropDef { name: "size", min: 1, max: 1, group: Group::Text, on: TEXT_ON, values: "number", doc: "text size in pixels" },
    PropDef { name: "weight", min: 1, max: 1, group: Group::Text, on: TEXT_ON, values: "regular | medium | semibold | bold | extrabold | black | 100…900", doc: "text weight" },
    PropDef { name: "color", min: 1, max: 1, group: Group::Text, on: TEXT_ON, values: "colour", doc: "text colour; also the default colour of lines and polys" },
    PropDef { name: "italic", min: 0, max: 0, group: Group::Text, on: TEXT_ON, values: "", doc: "italic text" },
    PropDef { name: "figures", min: 1, max: 1, group: Group::Text, on: TEXT_ON, values: "lining | oldstyle | tabular", doc: "the shape of the digits: as tall as capitals, old-style, or as tall and all as wide, to line up in columns" },
    PropDef { name: "balance", min: 0, max: 0, group: Group::Text, on: TEXT_ON, values: "", doc: "lines of even length, so a title does not end on a lone word" },
    PropDef { name: "strike", min: 0, max: 1, group: Group::Text, on: TEXT_ON, values: "[colour] | none", doc: "a line through the words, in the text colour or the one given; none takes it off a span" },
    PropDef { name: "underline", min: 0, max: 1, group: Group::Text, on: TEXT_ON, values: "[colour] | none", doc: "a line under the words, in the text colour or the one given; none takes it off a span" },
    PropDef { name: "upper", min: 0, max: 0, group: Group::Text, on: TEXT_ON, values: "", doc: "capital letters" },
    PropDef { name: "leading", min: 1, max: 1, group: Group::Text, on: TEXT_ON, values: "number", doc: "line height as a multiple of the size (1.25)" },
    PropDef { name: "tracking", min: 1, max: 1, group: Group::Text, on: TEXT_ON, values: "number", doc: "letter spacing in em" },
    PropDef { name: "w", min: 1, max: 1, group: Group::Size, on: ANY, values: "pixels | percentage | auto", doc: "width" },
    PropDef { name: "h", min: 1, max: 1, group: Group::Size, on: ANY, values: "pixels | percentage | auto", doc: "height" },
    PropDef { name: "min_w", min: 1, max: 1, group: Group::Size, on: ANY, values: "pixels | percentage", doc: "smallest width" },
    PropDef { name: "max_w", min: 1, max: 1, group: Group::Size, on: ANY, values: "pixels | percentage", doc: "largest width" },
    PropDef { name: "min_h", min: 1, max: 1, group: Group::Size, on: ANY, values: "pixels | percentage", doc: "smallest height" },
    PropDef { name: "max_h", min: 1, max: 1, group: Group::Size, on: ANY, values: "pixels | percentage", doc: "largest height" },
    PropDef { name: "grow", min: 1, max: 1, group: Group::Size, on: ANY, values: "number", doc: "share of the free space along the parent, by weight" },
    PropDef { name: "shrink", min: 1, max: 1, group: Group::Size, on: ANY, values: "number", doc: "how much it gives up when space is short (1; 0 never)" },
    PropDef { name: "ratio", min: 1, max: 1, group: Group::Size, on: ANY, values: "number", doc: "width divided by height" },
    PropDef { name: "scale", min: 1, max: 1, group: Group::Size, on: &["column", "row", "stack", "grid", "list", "table", "plot", "text", "rect", "ellipse", "line", "poly", "arc", "image"], values: "number", doc: "draws it and all it holds this many times as large, from its top left corner; the layout sees the scaled size" },
    PropDef { name: "padding", min: 1, max: 4, group: Group::Size, on: ANY, values: "1 to 4 numbers, as in CSS", doc: "space inside the edge" },
    PropDef { name: "at", min: 2, max: 4, group: Group::Size, on: ANY, values: "x y [x2 y2]", doc: "out of the flow, from the parent's top left corner; in a plot, at a data point, or with two points the box between them (where the two share an x or a y, `w` or `h` and `place` give that side)" },
    PropDef { name: "place", min: 1, max: 1, group: Group::Size, on: ANY, values: "left | center | right | top | middle | bottom | top_left | top_right | bottom_left | bottom_right | stretch", doc: "where it sits in its parent: across a column or down a row, anywhere in a stack (the axis it does not name follows the stack), around its point in a plot" },
    PropDef { name: "gap", min: 1, max: 2, group: Group::Arrange, on: &["slide", "column", "row", "stack", "grid", "plot", "list", "table"], values: "number [number]", doc: "space between children (between rows, between columns; in a list, between items and between marker and item)" },
    PropDef { name: "align", min: 1, max: 1, group: Group::Arrange, on: &["slide", "column", "row", "stack", "grid", "plot", "table", "text"], values: "left | center | right | stretch | between | around | evenly", doc: "how the children are arranged across the width; on a table or one of its rows, the cells in their columns; on a text, its lines" },
    PropDef { name: "valign", min: 1, max: 1, group: Group::Arrange, on: &["slide", "column", "row", "stack", "grid", "plot", "table"], values: "top | middle | bottom | stretch | between | around | evenly", doc: "how the children are arranged down the height; on a table or one of its rows, the cells in their row" },
    PropDef { name: "flow", min: 1, max: 1, group: Group::Arrange, on: &["grid"], values: "across | down", doc: "the order a grid fills its cells: along each row (across, the default) or down each column" },
    PropDef { name: "fill", min: 1, max: 1, group: Group::Paint, on: &["*", "deck"], values: "colour | gradient(…) | radial(…) | none", doc: "the inside" },
    PropDef { name: "stroke", min: 1, max: 2, group: Group::Paint, on: ANY, values: "colour or gradient [width] | none", doc: "the outline (width 2); none takes it off" },
    PropDef { name: "dash", min: 1, max: 2, group: Group::Paint, on: ANY, values: "length [gap]", doc: "the stroke in dashes with round ends, each as long as the length, the gap between them as long as the gap (the length); `dash 0 10` draws dots" },
    PropDef { name: "radius", min: 1, max: 4, group: Group::Paint, on: ANY, values: "1 to 4 numbers, as in CSS", doc: "rounded corners: all, or top left, top right, bottom right, bottom left; on an arc with `thick`, round ends" },
    PropDef { name: "opacity", min: 1, max: 1, group: Group::Paint, on: ANY, values: "0…1", doc: "transparency of the element and what it holds" },
    PropDef { name: "shadow", min: 1, max: 3, group: Group::Paint, on: ANY, values: "blur [offset] [colour]", doc: "a soft shadow below; on a line, poly, arc or ellipse it follows the shape, and with offset 0 it is a glow" },
    PropDef { name: "rotate", min: 1, max: 1, group: Group::Paint, on: ANY, values: "degrees", doc: "turns it around its centre; drawing only, the layout does not see it" },
    PropDef { name: "clip", min: 0, max: 0, group: Group::Paint, on: &["slide", "column", "row", "stack", "grid", "plot", "list", "table"], values: "", doc: "cuts what it holds to its rounded box" },
    PropDef { name: "page", min: 2, max: 2, group: Group::Deck, on: &["deck"], values: "width height", doc: "page size in pixels (1920 1080)" },
    PropDef { name: "accent", min: 1, max: 1, group: Group::Text, on: TEXT_ON, values: "colour", doc: "the colour of *emphasis* inside; on the deck line, also the value of `accent`" },
    PropDef { name: "smooth", min: 0, max: 0, group: Group::Poly, on: &["poly"], values: "", doc: "a curve through the points" },
    PropDef { name: "closed", min: 0, max: 0, group: Group::Poly, on: &["poly"], values: "", doc: "back to the first point, filled" },
    PropDef { name: "area", min: 0, max: 0, group: Group::Poly, on: &["poly"], values: "", doc: "filled down to the bottom of its box" },
    PropDef { name: "from", min: 1, max: 1, group: Group::Arc, on: &["arc"], values: "degrees", doc: "start angle, clockwise from the top (0)" },
    PropDef { name: "to", min: 1, max: 1, group: Group::Arc, on: &["arc"], values: "degrees", doc: "end angle (360)" },
    PropDef { name: "thick", min: 1, max: 1, group: Group::Arc, on: &["arc"], values: "number", doc: "ring width; without it a wedge" },
    PropDef { name: "fit", min: 1, max: 1, group: Group::Image, on: &["image"], values: "cover | contain", doc: "cover fills the box and cuts what is beyond it; contain shows all of it (cover)" },
    PropDef { name: "marker", min: 1, max: 2, group: Group::List, on: &["list"], values: "\"text\" | number | none [colour]", doc: "what comes before each item: a text such as \"•\" (the default) or \"→\", `number` for 1. 2. 3., or none; in the text colour or the one given" },
    PropDef { name: "xrange", min: 2, max: 2, group: Group::Plot, on: &["plot"], values: "min max", doc: "data values at the left and right edges" },
    PropDef { name: "yrange", min: 2, max: 2, group: Group::Plot, on: &["plot"], values: "min max", doc: "data values at the bottom and top edges" },
];

pub fn prop(name: &str) -> Option<&'static PropDef> {
    PROPS.iter().find(|p| p.name == name)
}

pub fn prop_names() -> Vec<&'static str> {
    PROPS.iter().map(|p| p.name).collect()
}

/// Whether `p` may be written on `kind` (an element name, `deck` or `span`).
pub fn applies(p: &PropDef, kind: &str) -> bool {
    p.on.contains(&kind) || (p.on.contains(&"*") && kind != "deck" && kind != "span")
}

/// «it goes on …», for the error of a property in the wrong place.
pub fn where_it_goes(p: &PropDef) -> String {
    if p.on.contains(&"*") {
        return String::from("it goes on elements");
    }
    format!("it goes on {}", p.on.join(", "))
}

/// The reference of elements and properties, in Markdown.
pub fn reference() -> String {
    let mut out = String::from("## Elements\n\n| element | what it is |\n|---|---|\n");
    for e in ELEMENTS {
        out.push_str(&format!("| `{}` | {} |\n", e.name, e.doc.replace('|', "\\|")));
    }
    out.push_str("\n## Properties\n\n| property | values | on | what it does |\n|---|---|---|---|\n");
    for p in PROPS {
        let on = if p.on.contains(&"*") { String::from("every element") } else { p.on.join(", ") };
        let on = if p.on.contains(&"deck") && p.on.contains(&"*") { format!("{on}, deck") } else { on };
        out.push_str(&format!("| `{}` | {} | {} | {} |\n", p.name, p.values.replace('|', "\\|"), on, p.doc.replace('|', "\\|")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_unique_and_every_list_is_known() {
        let mut names = prop_names();
        names.sort();
        let n = names.len();
        names.dedup();
        assert_eq!(n, names.len(), "a property is described twice");
        for p in PROPS {
            for on in p.on {
                assert!(*on == "*" || *on == "deck" || *on == "span" || element(on).is_some(), "{} names {on}", p.name);
            }
        }
    }

    #[test]
    fn placement_rules() {
        assert!(applies(prop("gap").unwrap(), "row"));
        assert!(!applies(prop("gap").unwrap(), "text"));
        assert!(applies(prop("size").unwrap(), "span"));
        assert!(!applies(prop("w").unwrap(), "deck"));
        assert!(applies(prop("fill").unwrap(), "deck"));
    }
}
