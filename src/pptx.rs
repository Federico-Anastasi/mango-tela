//! Pages to .pptx: shapes PowerPoint can edit, placed where the layout put them.

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::sync::Arc;

use zip::write::SimpleFileOptions;

use crate::eval::{Paint, Picture, Rgba};
use crate::fonts::FontSet;
use crate::{Compiled, Diagnostic};

mod embed;
mod slide;
mod text;

/// One pixel of a slide is this many EMU (English Metric Units, 914400 to the inch): a 1920 pixel slide is 13.33 inches.
const EMU_PER_PX: f32 = 6350.0;

const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;

fn emu(px: f32) -> i64 {
    (px * EMU_PER_PX).round() as i64
}

fn esc(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

fn hex(c: Rgba) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// A part of the package: its name inside the zip, its content type (empty when the extension says it), its bytes.
struct Part {
    name: String,
    kind: &'static str,
    data: Vec<u8>,
}

/// A relationship from one part to another: its id, what it points to, and the target relative to the part.
struct Rel {
    id: String,
    kind: &'static str,
    target: String,
}

fn rel(id: impl ToString, kind: &'static str, target: impl ToString) -> Rel {
    Rel { id: id.to_string(), kind, target: target.to_string() }
}

fn rels(items: &[Rel]) -> String {
    let mut out = format!(r#"{XML}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
    for Rel { id, kind, target } in items {
        let _ = write!(out, r#"<Relationship Id="{id}" Type="{NS_R}/{kind}" Target="{target}"/>"#);
    }
    out.push_str("</Relationships>");
    out
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Let PowerPoint break the lines of a text where it fits them, instead of where Tela broke them.
    pub reflow: bool,
    /// Refuse a deck when something in it can only be written roughly: what a clip cuts that PowerPoint cannot cut.
    pub strict: bool,
}

/// The package, and what the page has that PowerPoint cannot show as it is.
pub struct Exported {
    pub bytes: Vec<u8>,
    pub warnings: Vec<Diagnostic>,
}

/// The pictures of a deck, each stored once however many times it is drawn.
#[derive(Default)]
struct Media {
    /// The file as the deck has it, and the part it is stored as.
    files: Vec<(Arc<[u8]>, String, Vec<u8>)>,
}

impl Media {
    /// The part's name under `ppt/media/`. PowerPoint opens PNG and JPEG everywhere: a WebP picture is stored as PNG.
    fn add(&mut self, picture: &Picture) -> Result<String, String> {
        if let Some((_, name, _)) = self.files.iter().find(|(source, _, _)| Arc::ptr_eq(source, &picture.0) || **source == *picture.0) {
            return Ok(name.clone());
        }
        let (ext, bytes) = match imagesize::image_type(&picture.0) {
            Ok(imagesize::ImageType::Png) => ("png", picture.0.to_vec()),
            Ok(imagesize::ImageType::Jpeg) => ("jpeg", picture.0.to_vec()),
            Ok(imagesize::ImageType::Webp) => ("png", webp_as_png(&picture.0)?),
            _ => return Err(String::from("a picture that is not a PNG, JPEG or WebP image")),
        };
        let name = format!("image{}.{ext}", self.files.len() + 1);
        self.files.push((picture.0.clone(), name.clone(), bytes));
        Ok(name)
    }
}

fn webp_as_png(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(data)).map_err(|e| format!("a WebP picture that cannot be read: {e}"))?;
    let (w, h) = decoder.dimensions();
    let mut pixels = vec![0; decoder.output_buffer_size().ok_or("a WebP picture too large to read")?];
    decoder.read_image(&mut pixels).map_err(|e| format!("a WebP picture that cannot be read: {e}"))?;
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(if decoder.has_alpha() { png::ColorType::Rgba } else { png::ColorType::Rgb });
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().and_then(|mut writer| writer.write_image_data(&pixels)).map_err(|e| format!("a picture that cannot be written as PNG: {e}"))?;
    Ok(out)
}

/// The deck as a .pptx package: a slide for each page, and notes for the slides that have them.
pub fn document(c: &Compiled, fonts: &FontSet, opts: &Options) -> Result<Exported, String> {
    let first = c.pages.first().ok_or("no slides to write")?;
    let mut parts: Vec<Part> = Vec::new();
    let mut part = |name: &str, kind: &'static str, data: String| parts.push(Part { name: name.to_string(), kind, data: data.into_bytes() });

    let mut warnings = Vec::new();
    let mut media = Media::default();
    let mut faces = text::Faces::new(fonts);
    let any_notes = c.pages.iter().any(|p| !p.notes.is_empty());
    let mut presentation_rels = vec![rel("rId1", "slideMaster", "slideMasters/slideMaster1.xml")];
    let mut slide_ids = String::new();
    for (i, page) in c.pages.iter().enumerate() {
        let n = i + 1;
        let id = format!("rId{}", n + 1);
        let _ = write!(slide_ids, r#"<p:sldId id="{}" r:id="{id}"/>"#, 255 + n);
        presentation_rels.push(rel(id, "slide", format!("slides/slide{n}.xml")));
        let drawn = slide::xml(page, &mut faces, opts, &mut media)?;
        warnings.extend(drawn.warnings);
        part(&format!("ppt/slides/slide{n}.xml"), "presentationml.slide+xml", drawn.xml);
        let mut slide_rels = vec![rel("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml")];
        slide_rels.extend(drawn.rels);
        if !page.notes.is_empty() {
            slide_rels.push(rel(format!("rId{}", slide_rels.len() + 1), "notesSlide", format!("../notesSlides/notesSlide{n}.xml")));
            part(&format!("ppt/notesSlides/notesSlide{n}.xml"), "presentationml.notesSlide+xml", notes_slide(&page.notes));
            part(
                &format!("ppt/notesSlides/_rels/notesSlide{n}.xml.rels"),
                "",
                rels(&[rel("rId1", "notesMaster", "../notesMasters/notesMaster1.xml"), rel("rId2", "slide", format!("../slides/slide{n}.xml"))]),
            );
        }
        part(&format!("ppt/slides/_rels/slide{n}.xml.rels"), "", rels(&slide_rels));
    }
    presentation_rels.push(rel(format!("rId{}", c.pages.len() + 2), "theme", "theme/theme1.xml"));
    let mut notes_master_id = String::new();
    if any_notes {
        presentation_rels.push(rel(format!("rId{}", c.pages.len() + 3), "notesMaster", "notesMasters/notesMaster1.xml"));
        notes_master_id = format!(r#"<p:notesMasterIdLst><p:notesMasterId r:id="rId{}"/></p:notesMasterIdLst>"#, c.pages.len() + 3);
        part("ppt/notesMasters/notesMaster1.xml", "presentationml.notesMaster+xml", notes_master(first.width, first.height));
        part("ppt/notesMasters/_rels/notesMaster1.xml.rels", "", rels(&[rel("rId1", "theme", "../theme/theme2.xml")]));
        part("ppt/theme/theme2.xml", "theme+xml", theme(c));
    }
    let embedded = embed::fonts(&faces, presentation_rels.len() + 1, &mut warnings);
    presentation_rels.extend(embedded.rels);
    part(
        "ppt/presentation.xml",
        "presentationml.presentation.main+xml",
        format!(
            r#"{XML}<p:presentation xmlns:a="{NS_A}" xmlns:r="{NS_R}" xmlns:p="{NS_P}"{}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>{notes_master_id}<p:sldIdLst>{slide_ids}</p:sldIdLst><p:sldSz cx="{}" cy="{}"/><p:notesSz cx="6858000" cy="9144000"/>{}</p:presentation>"#,
            embedded.attributes,
            emu(first.width),
            emu(first.height),
            embedded.list
        ),
    );
    part("ppt/_rels/presentation.xml.rels", "", rels(&presentation_rels));
    part("ppt/slideMasters/slideMaster1.xml", "presentationml.slideMaster+xml", master());
    part("ppt/slideMasters/_rels/slideMaster1.xml.rels", "", rels(&[rel("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml"), rel("rId2", "theme", "../theme/theme1.xml")]));
    part("ppt/slideLayouts/slideLayout1.xml", "presentationml.slideLayout+xml", layout());
    part("ppt/slideLayouts/_rels/slideLayout1.xml.rels", "", rels(&[rel("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")]));
    part("ppt/theme/theme1.xml", "theme+xml", theme(c));
    part(
        "docProps/app.xml",
        "extended-properties+xml",
        format!(r#"{XML}<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Tela</Application><Slides>{}</Slides></Properties>"#, c.pages.len()),
    );
    part("_rels/.rels", "", rels(&[rel("rId1", "officeDocument", "ppt/presentation.xml"), rel("rId2", "extended-properties", "docProps/app.xml")]));
    parts.extend(embedded.parts);
    for (_, name, bytes) in media.files {
        parts.push(Part { name: format!("ppt/media/{name}"), kind: "", data: bytes });
    }
    warnings.sort_by_key(|d| (d.line, d.message.clone()));
    warnings.dedup();
    Ok(Exported { bytes: pack(&parts)?, warnings })
}

/// The page of notes for one slide: its picture and, in a paragraph each, what the speaker says.
fn notes_slide(notes: &[String]) -> String {
    let paragraphs: String = notes.iter().map(|n| format!(r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>{}</a:t></a:r></a:p>"#, esc(n))).collect();
    format!(
        r#"{XML}<p:notes xmlns:a="{NS_A}" xmlns:r="{NS_R}" xmlns:p="{NS_P}"><p:cSld>{TREE_OPEN}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Slide Image Placeholder 1"/><p:cNvSpPr><a:spLocks noGrp="1" noRot="1" noChangeAspect="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Notes Placeholder 2"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{paragraphs}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#
    )
}

/// The notes page's layout: the slide's picture on top, the notes under it.
fn notes_master(width: f32, height: f32) -> String {
    let picture_height = (5_486_400.0 * height / width).round() as i64;
    format!(
        r#"{XML}<p:notesMaster xmlns:a="{NS_A}" xmlns:r="{NS_R}" xmlns:p="{NS_P}"><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg>{TREE_OPEN}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Slide Image Placeholder 1"/><p:cNvSpPr><a:spLocks noGrp="1" noRot="1" noChangeAspect="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldImg" idx="2"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="685800" y="1143000"/><a:ext cx="5486400" cy="{picture_height}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln w="12700"><a:solidFill><a:prstClr val="black"/></a:solidFill></a:ln></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Notes Placeholder 2"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" sz="quarter" idx="3"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="685800" y="4400550"/><a:ext cx="5486400" cy="3600450"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0"/><a:lstStyle/><a:p><a:pPr lvl="0"/><a:r><a:rPr lang="en-US"/><a:t>Notes</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:notesStyle><a:lvl1pPr marL="0" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:defRPr sz="1200" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:lvl1pPr></p:notesStyle></p:notesMaster>"#
    )
}

/// The zip: the content types first, then every part with the type it declares.
fn pack(parts: &[Part]) -> Result<Vec<u8>, String> {
    let mut types = format!(r#"{XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#);
    for (ext, kind) in [("png", "image/png"), ("jpeg", "image/jpeg"), ("fntdata", "application/x-fontdata")] {
        if parts.iter().any(|p| p.name.ends_with(&format!(".{ext}"))) {
            let _ = write!(types, r#"<Default Extension="{ext}" ContentType="{kind}"/>"#);
        }
    }
    for p in parts.iter().filter(|p| !p.kind.is_empty()) {
        let _ = write!(types, r#"<Override PartName="/{}" ContentType="application/vnd.openxmlformats-officedocument.{}"/>"#, p.name, p.kind);
    }
    types.push_str("</Types>");
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let all = std::iter::once(("[Content_Types].xml", types.as_bytes())).chain(parts.iter().map(|p| (p.name.as_str(), p.data.as_slice())));
    for (name, data) in all {
        zip.start_file(name, options).map_err(|e| format!("{name}: {e}"))?;
        zip.write_all(data).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

/// The colours and font the deck line sets, so PowerPoint's colour picker and font box show the brand: the deck's text
/// and fill, its accent, then the first colours the deck names.
fn theme(c: &Compiled) -> String {
    let fill = match &c.deck.fill {
        Paint::Solid(f) => *f,
        Paint::Linear { stops, .. } | Paint::Radial { stops } => stops.first().copied().unwrap_or([255, 255, 255, 255]),
    };
    let named = c.palette.iter().map(|(_, color)| *color).filter(|color| color[3] == 255 && *color != c.deck.accent);
    let spare = [[0x7F, 0x7F, 0x7F, 255], [0xA6, 0xA6, 0xA6, 255], [0x59, 0x59, 0x59, 255], [0xBF, 0xBF, 0xBF, 255], [0x40, 0x40, 0x40, 255]];
    let mut accents: Vec<Rgba> = vec![c.deck.accent];
    for color in named.chain(spare) {
        if accents.len() < 6 && !accents.contains(&color) {
            accents.push(color);
        }
    }
    let mut scheme = String::new();
    for (slot, color) in [("dk1", c.deck.color), ("lt1", fill), ("dk2", c.deck.color), ("lt2", fill)] {
        let _ = write!(scheme, r#"<a:{slot}><a:srgbClr val="{}"/></a:{slot}>"#, hex(color));
    }
    for (i, color) in accents.iter().enumerate() {
        let _ = write!(scheme, r#"<a:accent{n}><a:srgbClr val="{}"/></a:accent{n}>"#, hex(*color), n = i + 1);
    }
    let _ = write!(scheme, r#"<a:hlink><a:srgbClr val="{}"/></a:hlink><a:folHlink><a:srgbClr val="{}"/></a:folHlink>"#, hex(c.deck.accent), hex(c.deck.color));
    let font = esc(&c.deck.font);
    let fonts = format!(r#"<a:latin typeface="{font}"/><a:ea typeface=""/><a:cs typeface=""/>"#);
    let solid = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    let line = r#"<a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>"#;
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!(
        r#"{XML}<a:theme xmlns:a="{NS_A}" name="Tela"><a:themeElements><a:clrScheme name="Tela">{scheme}</a:clrScheme><a:fontScheme name="Tela"><a:majorFont>{fonts}</a:majorFont><a:minorFont>{fonts}</a:minorFont></a:fontScheme><a:fmtScheme name="Tela"><a:fillStyleLst>{}</a:fillStyleLst><a:lnStyleLst>{}</a:lnStyleLst><a:effectStyleLst>{}</a:effectStyleLst><a:bgFillStyleLst>{}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#,
        solid.repeat(3),
        line.repeat(3),
        effect.repeat(3),
        solid.repeat(3)
    )
}

/// The start of a shape tree: its own group, which holds the shapes.
const TREE_OPEN: &str = r#"<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#;

/// The one master: the theme's background and no placeholders.
fn master() -> String {
    format!(
        r#"{XML}<p:sldMaster xmlns:a="{NS_A}" xmlns:r="{NS_R}" xmlns:p="{NS_P}"><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg>{TREE_OPEN}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr/></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:defRPr/></a:lvl1pPr></p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr/></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>"#
    )
}

fn layout() -> String {
    format!(r#"{XML}<p:sldLayout xmlns:a="{NS_A}" xmlns:r="{NS_R}" xmlns:p="{NS_P}" type="blank" preserve="1"><p:cSld name="Blank">{TREE_OPEN}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn a_deck_without_slides_writes_nothing() {
        let mut fonts = crate::fonts::FontSet::new();
        let c = crate::compile("", &HashMap::<String, String>::new(), &mut fonts);
        assert!(document(&c, &fonts, &Options::default()).is_err());
    }

    #[test]
    fn text_is_escaped_for_xml() {
        assert_eq!(esc("a < b & \"c\"\u{1}"), "a &lt; b &amp; &quot;c&quot;");
    }
}
