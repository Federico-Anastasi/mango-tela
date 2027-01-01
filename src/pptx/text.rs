//! Text as PowerPoint sets it: a text frame, a paragraph for each of Tela's, a run for each piece of one style.

use std::collections::HashMap;
use std::fmt::Write as _;

use cosmic_text::fontdb;

use super::{emu, esc, Options};
use crate::eval::{Rgba, TextAlign};
use crate::fonts::FontSet;
use crate::layout::{Piece, TextBlock, TextLine};

type Box4 = (f32, f32, f32, f32);

/// Where PowerPoint puts the first baseline of a line of exact height, as a share of that height, measured in six
/// fonts (Arial, Calibri, Times New Roman, Consolas, Georgia, Verdana); it does not depend on the font.
const BASELINE_IN_LINE: f32 = 0.75;
/// And the little more the measurements show, as a share of the font size.
const BASELINE_EXTRA: f32 = 0.01;

/// How far below the top of a line of exact height `height` and text of `size` PowerPoint puts its baseline.
pub(super) fn baseline_in_line(height: f32, size: f32) -> f32 {
    BASELINE_IN_LINE * height + BASELINE_EXTRA * size
}

/// A face as PowerPoint names it: the typeface, and whether it is the bold or the italic of it.
#[derive(Clone)]
pub(super) struct Typeface {
    name: String,
    bold: bool,
    italic: bool,
}

/// A face the deck uses, with the typeface and switches it is written under.
pub(super) struct Used {
    pub(super) id: fontdb::ID,
    pub(super) name: String,
    pub(super) bold: bool,
    pub(super) italic: bool,
}

/// Typefaces of the fonts a deck uses, named once each.
pub(super) struct Faces<'a> {
    fonts: &'a FontSet,
    named: HashMap<fontdb::ID, Typeface>,
}

impl<'a> Faces<'a> {
    pub(super) fn new(fonts: &'a FontSet) -> Self {
        Self { fonts, named: HashMap::new() }
    }

    /// How the face is named to PowerPoint, and what is lost when it cannot be. PowerPoint finds a face by the name
    /// font installers list it under and a bold and an italic switch. A static instance of a family with a style of its
    /// own ("Archivo SemiBold", "Inter Medium") is written by family and style, with the bold switch off; one without
    /// can only be written as regular or bold.
    fn typeface(&mut self, id: fontdb::ID, said: &mut Vec<String>) -> Typeface {
        if let Some(t) = self.named.get(&id) {
            return t.clone();
        }
        let face = &self.fonts.faces[&id];
        let name_of = |f: &ttf_parser::Face, id: u16| f.names().into_iter().find(|n| n.name_id == id && n.is_unicode()).and_then(|n| n.to_string());
        let parsed = ttf_parser::Face::parse((*face.data).as_ref(), face.index).ok();
        let styled = parsed.as_ref().and_then(|f| {
            let style = name_of(f, ttf_parser::name_id::TYPOGRAPHIC_SUBFAMILY)?;
            let plain = ["regular", "bold", "italic", "bold italic"].iter().any(|s| style.eq_ignore_ascii_case(s));
            let family = name_of(f, ttf_parser::name_id::TYPOGRAPHIC_FAMILY)?;
            (!plain).then(|| format!("{family} {style}"))
        });
        let own_name = styled.is_some();
        let name = styled.or_else(|| parsed.as_ref().and_then(|f| name_of(f, ttf_parser::name_id::FAMILY))).unwrap_or_else(|| face.family.clone());
        let bold = !own_name && face.weight >= 600;
        if !own_name && !matches!(face.weight, 400 | 700) {
            said.push(format!("{} weight {} has no name of its own in PowerPoint: it is written as {}", face.family, face.weight, if bold { "bold" } else { "regular" }));
        }
        let t = Typeface { name, bold, italic: face.italic };
        self.named.insert(id, t.clone());
        t
    }

    pub(super) fn fonts(&self) -> &FontSet {
        self.fonts
    }

    /// Every face written so far.
    pub(super) fn used(&self) -> Vec<Used> {
        let mut all: Vec<Used> = self.named.iter().map(|(id, t)| Used { id: *id, name: t.name.clone(), bold: t.bold, italic: t.italic }).collect();
        all.sort_by(|a, b| (&a.name, a.bold, a.italic).cmp(&(&b.name, b.bold, b.italic)));
        all
    }

    /// The name PowerPoint knows the face by.
    pub(super) fn name(&mut self, id: fontdb::ID, said: &mut Vec<String>) -> String {
        self.typeface(id, said).name
    }
}

fn run_properties(tag: &str, p: &Piece, faces: &mut Faces, said: &mut Vec<String>) -> String {
    let t = faces.typeface(p.face, said);
    let mut attrs = format!(r#" lang="en-US" sz="{}""#, (p.size * 50.0).round() as i64);
    if t.bold {
        attrs.push_str(r#" b="1""#);
    }
    if t.italic {
        attrs.push_str(r#" i="1""#);
    }
    if p.underline.is_some() {
        attrs.push_str(r#" u="sng""#);
    }
    if p.strike.is_some() {
        attrs.push_str(r#" strike="sngStrike""#);
    }
    if p.tracking != 0.0 {
        let _ = write!(attrs, r#" spc="{}""#, (p.tracking * p.size * 50.0).round() as i64);
    }
    let underline = p.underline.filter(|u| *u != p.color).map(|u| format!("<a:uFill><a:solidFill>{}</a:solidFill></a:uFill>", super::slide::color(u, p.opacity))).unwrap_or_default();
    format!(
        r#"<a:{tag}{attrs}><a:solidFill>{}</a:solidFill>{underline}<a:latin typeface="{n}"/><a:cs typeface="{n}"/></a:{tag}>"#,
        super::slide::color(p.color, p.opacity),
        n = esc(&t.name)
    )
}

/// The mark before a paragraph, with the colour and the face of the one the layout drew.
pub(super) enum Bullet {
    None,
    Char { text: String, color: Rgba, opacity: f32, face: String },
    Number { color: Rgba, opacity: f32, face: String },
}

/// What a paragraph has besides its words: how far in it starts, where its mark hangs, how far down from the line
/// before it, and its mark.
pub(super) struct Format {
    /// In pixels.
    pub(super) margin: f32,
    /// How far the mark hangs left of the margin; the words of the first line start at the margin.
    pub(super) hang: f32,
    pub(super) level: usize,
    /// Room added above, over what the line's height gives.
    pub(super) before: f32,
    pub(super) bullet: Bullet,
}

impl Format {
    pub(super) fn plain() -> Self {
        Self { margin: 0.0, hang: 0.0, level: 0, before: 0.0, bullet: Bullet::None }
    }

    fn xml(&self, algn: &str, height: f32) -> String {
        let mark = match &self.bullet {
            Bullet::None => String::from("<a:buNone/>"),
            Bullet::Char { text, color, opacity, face } => format!(r#"<a:buClr>{}</a:buClr><a:buSzPct val="100000"/><a:buFont typeface="{}"/><a:buChar char="{}"/>"#, super::slide::color(*color, *opacity), esc(face), esc(text)),
            Bullet::Number { color, opacity, face } => format!(r#"<a:buClr>{}</a:buClr><a:buSzPct val="100000"/><a:buFont typeface="{}"/><a:buAutoNum type="arabicPeriod"/>"#, super::slide::color(*color, *opacity), esc(face)),
        };
        format!(
            r#"<a:pPr marL="{}" indent="{}" lvl="{}" algn="{algn}"><a:lnSpc><a:spcPts val="{}"/></a:lnSpc><a:spcBef><a:spcPts val="{}"/></a:spcBef><a:spcAft><a:spcPts val="0"/></a:spcAft>{mark}</a:pPr>"#,
            emu(self.margin),
            -emu(self.hang),
            self.level,
            (height * 50.0).round() as i64,
            (self.before * 50.0).round() as i64
        )
    }
}

/// One of Tela's paragraphs: its lines one after the other, each as tall as Tela made it. Without `reflow` every line
/// ends in a break, so the lines are where Tela broke them; with it the lines run on and PowerPoint breaks them.
pub(super) fn paragraph(lines: &[TextLine], align: TextAlign, reflow: bool, plain_size: f32, format: &Format, faces: &mut Faces, said: &mut Vec<String>) -> String {
    let height = lines.iter().map(|l| l.height).fold(0.0, f32::max);
    let algn = match align {
        TextAlign::Left => "l",
        TextAlign::Center => "ctr",
        TextAlign::Right => "r",
    };
    let mut out = format!("<a:p>{}", format.xml(algn, height));
    let mut last_size = plain_size;
    for (i, line) in lines.iter().enumerate() {
        for (j, piece) in line.pieces.iter().enumerate() {
            let closes_line = j + 1 == line.pieces.len() && reflow && i + 1 < lines.len();
            let props = run_properties("rPr", piece, faces, said);
            if piece.slide_number {
                // The id is the one PowerPoint gives every slide number field.
                let _ = write!(out, r#"<a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}" type="slidenum">{props}<a:t>{}</a:t></a:fld>"#, esc(&piece.text));
                if closes_line {
                    let _ = write!(out, "<a:r>{props}<a:t> </a:t></a:r>");
                }
            } else {
                let text = if closes_line { format!("{} ", piece.text) } else { piece.text.clone() };
                let _ = write!(out, "<a:r>{props}<a:t>{}</a:t></a:r>", esc(&text));
            }
            last_size = piece.size;
        }
        if i + 1 < lines.len() && !reflow {
            let size = line.pieces.last().map_or(last_size, |p| p.size);
            let _ = write!(out, r#"<a:br><a:rPr lang="en-US" sz="{}"/></a:br>"#, (size * 50.0).round() as i64);
        }
    }
    let _ = write!(out, r#"<a:endParaRPr lang="en-US" sz="{}"/></a:p>"#, (last_size * 50.0).round() as i64);
    out
}

/// A text frame for a block of words whose box on the page is `bounds`: the box to draw, which may be taller or
/// wider than the element's, and the text body. The frame is anchored at the top with no autofit, and its top inset
/// puts the first baseline where Tela has it.
pub(super) fn frame(bounds: Box4, block: &TextBlock, opts: &Options, faces: &mut Faces, said: &mut Vec<String>) -> (Box4, String) {
    let (mut x, mut y, mut w, mut h) = bounds;
    let [top, right, bottom, left] = block.padding;
    let plain = block.paragraphs.iter().flatten().flat_map(|l| &l.pieces).next().map_or(32.0, |p| p.size);
    let mut paragraphs = String::new();
    for lines in &block.paragraphs {
        paragraphs.push_str(&paragraph(lines, block.align, opts.reflow, plain, &Format::plain(), faces, said));
    }
    if paragraphs.is_empty() {
        paragraphs.push_str(&format!(r#"<a:p><a:endParaRPr lang="en-US" sz="{}"/></a:p>"#, (plain * 50.0).round() as i64));
    }
    let first = block.paragraphs.first().and_then(|p| p.first());
    let (line_height, size) = first.map_or((plain * 1.25, plain), |l| (block.paragraphs[0].iter().map(|l| l.height).fold(0.0, f32::max), l.pieces.first().map_or(plain, |p| p.size)));
    let mut inset = first.map_or(top, |l| l.baseline - bounds.1 - baseline_in_line(line_height, size));
    if inset < 0.0 {
        y += inset;
        h -= inset;
        inset = 0.0;
    }
    if opts.reflow {
        // PowerPoint measures the words with the font it has, which may be a little wider than the one Tela has.
        let slack = 0.03 * (w - left - right).max(0.0);
        match block.align {
            TextAlign::Left => {}
            TextAlign::Right => x -= slack,
            TextAlign::Center => x -= slack / 2.0,
        }
        w += slack;
    }
    let wrap = if opts.reflow { "square" } else { "none" };
    let body = format!(
        r#"<p:txBody><a:bodyPr wrap="{wrap}" lIns="{}" tIns="{}" rIns="{}" bIns="{}" rtlCol="0" anchor="t"><a:noAutofit/></a:bodyPr><a:lstStyle/>{paragraphs}</p:txBody>"#,
        emu(left),
        emu(inset),
        emu(right),
        emu(bottom)
    );
    ((x, y, w, h), body)
}
