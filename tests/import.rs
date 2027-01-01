//! `tela import`: small hand-written packages for what the reader must resolve, the decks made with python-pptx and
//! with PowerPoint, and the command line.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use mango_tela::fonts::FontSet;
use mango_tela::import::{self, Imported, LossKind};
use mango_tela::compile;

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn rels(items: &[(&str, &str, &str)]) -> String {
    let body: String = items.iter().map(|(id, kind, target)| format!(r#"<Relationship Id="{id}" Type="{RELS}/{kind}" Target="{target}"/>"#)).collect();
    format!(r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{body}</Relationships>"#)
}

const THEME: &str = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements>
<a:clrScheme name="t"><a:dk1><a:srgbClr val="111111"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="223344"/></a:dk2><a:lt2><a:srgbClr val="EEE8DD"/></a:lt2>
<a:accent1><a:srgbClr val="E8590C"/></a:accent1><a:accent2><a:srgbClr val="1B6A6F"/></a:accent2><a:accent3><a:srgbClr val="808080"/></a:accent3><a:accent4><a:srgbClr val="808080"/></a:accent4><a:accent5><a:srgbClr val="808080"/></a:accent5><a:accent6><a:srgbClr val="808080"/></a:accent6>
<a:hlink><a:srgbClr val="0000FF"/></a:hlink><a:folHlink><a:srgbClr val="800080"/></a:folHlink></a:clrScheme>
<a:fontScheme name="f"><a:majorFont><a:latin typeface="Georgia"/></a:majorFont><a:minorFont><a:latin typeface="Arial"/></a:minorFont></a:fontScheme>
<a:fmtScheme name="x"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="12700"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme>
</a:themeElements></a:theme>"#;

/// What a package can have besides its one slide, layout and master.
#[derive(Default)]
struct Extras {
    /// Written in the layout after its shape tree, such as a colour mapping.
    layout_tail: &'static str,
    parts: Vec<(&'static str, String)>,
    /// Binary parts, such as pictures.
    blobs: Vec<(&'static str, Vec<u8>)>,
    slide_rels: Vec<(&'static str, &'static str, &'static str)>,
}

fn package(shapes: &str, layout_shapes: &str, notes: Option<&str>) -> Vec<u8> {
    package_with(shapes, layout_shapes, notes, Extras::default())
}

/// A package with one slide: `shapes` go in the slide's shape tree, `layout_shapes` in its layout's.
fn package_with(shapes: &str, layout_shapes: &str, notes: Option<&str>, extras: Extras) -> Vec<u8> {
    let tree = |inner: &str| format!(r#"<p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{inner}</p:spTree></p:cSld>"#);
    let master = format!(
        r#"<p:sldMaster {NS}>{}<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
<p:txStyles><p:titleStyle><a:lvl1pPr algn="l"><a:defRPr sz="4000" b="1"><a:latin typeface="+mj-lt"/></a:defRPr></a:lvl1pPr></p:titleStyle>
<p:bodyStyle><a:lvl1pPr marL="342900" indent="-342900"><a:spcBef><a:spcPts val="1000"/></a:spcBef><a:buChar char="&#8226;"/><a:defRPr sz="2800"/></a:lvl1pPr><a:lvl2pPr marL="742950" indent="-285750"><a:buChar char="&#8211;"/><a:defRPr sz="2400"/></a:lvl2pPr></p:bodyStyle>
<p:otherStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>"#,
        tree(r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="635000" y="635000"/><a:ext cx="10160000" cy="1270000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp>
<p:sp><p:nvSpPr><p:cNvPr id="3" name="Body"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="635000" y="2540000"/><a:ext cx="10160000" cy="3810000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp>"#)
    );
    let layout_tree = tree(&format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp>{layout_shapes}"#));
    let layout = format!(r#"<p:sldLayout {NS}>{layout_tree}{}</p:sldLayout>"#, extras.layout_tail);
    let slide = format!(r#"<p:sld {NS}>{}</p:sld>"#, tree(shapes));
    let presentation = format!(
        r#"<p:presentation {NS}><p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/>
<p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1800"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/></a:defRPr></a:lvl1pPr></p:defaultTextStyle></p:presentation>"#
    );
    let mut parts: Vec<(String, String)> = vec![
        ("ppt/presentation.xml".into(), presentation),
        ("ppt/_rels/presentation.xml.rels".into(), rels(&[("rId2", "slide", "slides/slide1.xml")])),
        ("ppt/slides/slide1.xml".into(), slide),
        ("ppt/slideLayouts/slideLayout1.xml".into(), layout),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels".into(), rels(&[("rId1", "slideMaster", "../slideMasters/slideMaster1.xml")])),
        ("ppt/slideMasters/slideMaster1.xml".into(), master),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels".into(), rels(&[("rId1", "theme", "../theme/theme1.xml")])),
        ("ppt/theme/theme1.xml".into(), THEME.into()),
    ];
    let mut slide_rels = vec![("rId1", "slideLayout", "../slideLayouts/slideLayout1.xml")];
    slide_rels.extend(extras.slide_rels);
    parts.extend(extras.parts.into_iter().map(|(name, text)| (name.to_string(), text)));
    if let Some(text) = notes {
        slide_rels.push(("rId2", "notesSlide", "../notesSlides/notesSlide1.xml"));
        let body: String = text.split('\n').map(|t| format!(r#"<a:p><a:r><a:t>{t}</a:t></a:r></a:p>"#)).collect();
        let sp = format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Notes"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody></p:sp>"#);
        parts.push(("ppt/notesSlides/notesSlide1.xml".into(), format!(r#"<p:notes {NS}>{}</p:notes>"#, tree(&sp))));
    }
    parts.push(("ppt/slides/_rels/slide1.xml.rels".into(), rels(&slide_rels)));
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    for (name, data) in extras.blobs {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// An `a:sp` with a rectangle outline, at pixels `(x, y, w, h)`; `inner` goes in `p:spPr` after the geometry.
fn sp(id: u32, (x, y, w, h): (u32, u32, u32, u32), inner: &str, text: &str) -> String {
    let e = |v: u32| v * 6350;
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{inner}</p:spPr>{text}</p:sp>"#,
        e(x),
        e(y),
        e(w),
        e(h)
    )
}

fn body(paragraphs: &str) -> String {
    format!(r#"<p:txBody><a:bodyPr/><a:lstStyle/>{paragraphs}</p:txBody>"#)
}

fn run(text: &str, props: &str) -> String {
    format!(r#"<a:r><a:rPr lang="en-US" {props}/><a:t>{text}</a:t></a:r>"#)
}

fn imported(bytes: &[u8]) -> Imported {
    let i = import::import(bytes, "t").expect("the package imports");
    let errors: Vec<_> = i.diagnostics.iter().filter(|d| !d.warning).collect();
    assert!(errors.is_empty(), "the deck compiles: {errors:?}\n{}", i.deck);
    i
}

fn lost(i: &Imported, what: &str) -> bool {
    i.losses.iter().any(|l| l.what == what)
}

/// Where the compiled deck puts the element on the first line that contains `needle`.
fn placed(i: &Imported, needle: &str) -> (f32, f32, f32, f32) {
    let line = i.deck.lines().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("no line with {needle}:\n{}", i.deck)) + 1;
    *boxes(i).get(&line).unwrap_or_else(|| panic!("line {line} is not drawn:\n{}", i.deck))
}

fn near((x, y, w, h): (f32, f32, f32, f32), want: (f32, f32, f32, f32)) -> bool {
    (x - want.0).abs() < 3.0 && (y - want.1).abs() < 3.0 && (w - want.2).abs() < 3.0 && (h - want.3).abs() < 3.0
}

/// The lines that place an element by its position.
fn ats(deck: &str) -> usize {
    deck.lines().filter(|l| l.contains(" at ")).count()
}

#[test]
fn a_shape_lands_where_it_was_in_pixels() {
    let i = imported(&package(&sp(10, (100, 50, 300, 120), r#"<a:solidFill><a:srgbClr val="1B6A6F"/></a:solidFill>"#, ""), "", None));
    assert!(i.deck.contains("rect w 300 h 120 fill accent2"), "a colour the theme names is written by its name: {}", i.deck);
    assert!(near(placed(&i, "rect w 300"), (100.0, 50.0, 300.0, 120.0)), "{}", i.deck);
    assert_eq!(ats(&i.deck), 0, "the slide's margins put it there: {}", i.deck);
    assert!(i.brand.contains("deck page 1920 1080"), "{}", i.brand);
}

#[test]
fn scheme_colours_follow_the_map_and_their_transforms() {
    let fill = r#"<a:solidFill><a:schemeClr val="bg2"><a:lumMod val="50000"/></a:schemeClr></a:solidFill><a:ln w="19050"><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:ln>"#;
    let i = imported(&package(&sp(10, (0, 0, 100, 100), fill, ""), "", None));
    // bg2 maps to lt2 (EEE8DD); half its luminance is a darker tan, not the theme colour itself.
    assert!(i.deck.contains("fill #"), "{}", i.deck);
    assert!(!i.deck.contains("fill lt2"), "{}", i.deck);
    assert!(i.deck.contains("stroke accent1 3"), "{}", i.deck);
    assert!(i.brand.contains("let accent1 = #E8590C"), "{}", i.brand);
}

#[test]
fn alpha_dash_gradient_and_shadow_are_carried() {
    let looks = r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="30000"><a:srgbClr val="00FF00"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill>
<a:ln w="12700"><a:solidFill><a:srgbClr val="102030"><a:alpha val="50000"/></a:srgbClr></a:solidFill><a:prstDash val="dash"/></a:ln>
<a:effectLst><a:outerShdw blurRad="127000" dist="63500" dir="5400000"><a:srgbClr val="000000"><a:alpha val="40000"/></a:srgbClr></a:outerShdw></a:effectLst>"#;
    let i = imported(&package(&sp(10, (0, 0, 100, 100), looks, ""), "", None));
    assert!(i.deck.contains("gradient(180,"), "{}", i.deck);
    assert!(i.deck.contains("stroke #10203080 2 dash"), "{}", i.deck);
    assert!(i.deck.contains("shadow 20 10 #00000066"), "{}", i.deck);
    assert!(lost(&i, "gradient stops"), "uneven stops are reported");
}

#[test]
fn text_runs_become_spans_and_special_characters_are_escaped() {
    let paragraph = format!("<a:p>{}{}{}</a:p>", run("Total: *5* of {n} ", r#"sz="2400""#), run("said \"yes\"", r#"sz="2400" b="1" i="1""#), r#"<a:fld id="{1}" type="slidenum"><a:rPr lang="en-US" sz="2400"/><a:t>3</a:t></a:fld>"#);
    let i = imported(&package(&sp(10, (100, 100, 800, 100), "", &body(&paragraph)), "", None));
    assert!(i.deck.contains(r#"text "Total: \*5\* of \{n\} " w 800"#), "{}", i.deck);
    let (x, y, ..) = placed(&i, "text \"Total");
    assert!((x - 100.0).abs() < 3.0 && (y - 100.0).abs() < 3.0, "{}", i.deck);
    assert!(i.deck.contains(r#"span "said \"yes\"" weight 700 italic"#), "{}", i.deck);
    assert!(i.deck.contains(r#"span "{slide_number}""#), "{}", i.deck);
    assert!(i.deck.contains("size 48"), "24 pt is 48 px: {}", i.deck);
}

#[test]
fn a_shape_with_a_fill_and_centred_text_is_a_stack_around_its_text() {
    let text = r#"<p:txBody><a:bodyPr anchor="ctr" lIns="0" rIns="0" tIns="63500" bIns="63500"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="2000"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:rPr><a:t>Go</a:t></a:r></a:p></p:txBody>"#;
    let i = imported(&package(&sp(10, (10, 20, 200, 80), r#"<a:solidFill><a:srgbClr val="E8590C"/></a:solidFill>"#, text), "", None));
    assert!(i.deck.contains("stack w 200 h 80 fill accent1 valign middle"), "{}", i.deck);
    assert!(near(placed(&i, "stack w 200"), (10.0, 20.0, 200.0, 80.0)), "{}", i.deck);
    assert!(i.deck.contains(r#"text "Go" padding 10 0 size 40 color lt1 align center"#), "{}", i.deck);
}

#[test]
fn a_group_places_its_children_from_its_own_corner_and_scales_them() {
    let child = |id: u32, x: u32, y: u32| format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="c"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="808080"/></a:solidFill></p:spPr></p:sp>"#, x * 6350, y * 6350, 100 * 6350, 50 * 6350);
    // The group is 400 by 200 on the slide; its children are drawn in a space of 200 by 100, so everything is twice as large.
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="g"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm rot="1800000"><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/><a:chOff x="{}" y="{}"/><a:chExt cx="{}" cy="{}"/></a:xfrm></p:grpSpPr>{}{}</p:grpSp>"#,
        300 * 6350,
        200 * 6350,
        400 * 6350,
        200 * 6350,
        1000 * 6350,
        1000 * 6350,
        200 * 6350,
        100 * 6350,
        child(11, 1000, 1000),
        child(12, 1100, 1050)
    );
    let i = imported(&package(&group, "", None));
    assert!(i.deck.contains("stack w 400 h 200 rotate 30"), "a turned group stays whole: {}", i.deck);
    assert!(near(placed(&i, "rotate 30"), (300.0, 200.0, 400.0, 200.0)), "{}", i.deck);
    assert!(i.deck.contains("rect at 0 0 w 200 h 100"), "{}", i.deck);
    assert!(i.deck.contains("rect at 200 100 w 200 h 100"), "{}", i.deck);
}

#[test]
fn placeholders_take_their_box_style_and_bullets_from_the_layout_and_master() {
    let title = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Plan</a:t></a:r></a:p></p:txBody></p:sp>"#;
    let items = r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="B"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>First</a:t></a:r></a:p><a:p><a:pPr lvl="1"/><a:r><a:rPr lang="en-US"/><a:t>Detail</a:t></a:r></a:p><a:p><a:r><a:rPr lang="en-US"/><a:t>Second</a:t></a:r></a:p></p:txBody></p:sp>"#;
    let i = imported(&package(&format!("{title}{items}"), "", None));
    // The title sits at the master's box (100, 100, 1600 x 200), is anchored by its layout, and is bold 40 pt Georgia.
    assert!(i.deck.contains("stack w 1600 h 200 valign middle"), "{}", i.deck);
    assert!(near(placed(&i, "stack w 1600"), (100.0, 100.0, 1600.0, 200.0)), "{}", i.deck);
    assert!(i.deck.contains(r#"text "Plan" padding 7.2 14.4 font "Fraunces" size 80 weight 600"#), "{}", i.deck);
    // The body is a list with a nested one, from the master's body style.
    let (x, y, ..) = placed(&i, "list w 1600");
    assert!((x - 100.0).abs() < 3.0 && (y - 400.0).abs() < 3.0, "{}", i.deck);
    assert!(i.deck.contains("marker \"•\"") && i.deck.contains("marker \"–\""), "{}", i.deck);
    assert!(i.deck.contains("text \"Detail\""), "{}", i.deck);
    assert!(i.deck.contains("size 56"), "28 pt: {}", i.deck);
}

#[test]
fn layout_decorations_become_a_definition_and_notes_are_kept() {
    let decoration = sp(20, (0, 1000, 1920, 80), r#"<a:solidFill><a:schemeClr val="accent2"/></a:solidFill>"#, "");
    let i = imported(&package(&sp(10, (10, 10, 50, 50), "", ""), &decoration, Some("Open with the number.\nThen pause.")));
    assert!(i.brand.contains("def layout_") && i.brand.contains("rect at 0 1000 w 1920 h 80 fill accent2"), "{}", i.brand);
    assert!(i.deck.contains("notes \"Open with the number.\"") && i.deck.contains("notes \"Then pause.\""), "{}", i.deck);
    let call = i.deck.lines().filter(|l| l.trim_start().starts_with("layout_")).count();
    assert_eq!(call, 1, "{}", i.deck);
}

#[test]
fn free_form_paths_and_presets_become_polys_and_arcs() {
    let custom = r#"<p:sp><p:nvSpPr><p:cNvPr id="5" name="f"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="635000" y="635000"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="100" h="50"><a:moveTo><a:pt x="0" y="50"/></a:moveTo><a:lnTo><a:pt x="50" y="0"/></a:lnTo><a:lnTo><a:pt x="100" y="50"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom><a:solidFill><a:srgbClr val="808080"/></a:solidFill></p:spPr></p:sp>"#;
    let pie = r#"<p:sp><p:nvSpPr><p:cNvPr id="6" name="p"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="3175000" y="635000"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="pie"><a:avLst><a:gd name="adj1" fmla="val 0"/><a:gd name="adj2" fmla="val 5400000"/></a:avLst></a:prstGeom><a:solidFill><a:srgbClr val="E8590C"/></a:solidFill></p:spPr></p:sp>"#;
    let arrow = r#"<p:sp><p:nvSpPr><p:cNvPr id="7" name="a"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="635000" y="3175000"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:prstGeom prst="rightArrow"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="1B6A6F"/></a:solidFill></p:spPr></p:sp>"#;
    let cloud = r#"<p:sp><p:nvSpPr><p:cNvPr id="8" name="c"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="3175000" y="3175000"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:prstGeom prst="cloud"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="1B6A6F"/></a:solidFill></p:spPr></p:sp>"#;
    let i = imported(&package(&format!("{custom}{pie}{arrow}{cloud}"), "", None));
    assert!(i.deck.contains("poly [[0,1],[0.5,0],[1,1]] w 200 h 100 closed fill"), "{}", i.deck);
    assert!(near(placed(&i, "poly [[0,1]"), (100.0, 100.0, 200.0, 100.0)), "{}", i.deck);
    assert!(i.deck.contains("arc w 200 h 200 from 90 to 180 fill"), "{}", i.deck);
    assert!(near(placed(&i, "arc w 200"), (500.0, 100.0, 200.0, 200.0)), "{}", i.deck);
    assert!(i.deck.lines().any(|l| l.contains("poly [[0,0.25]") && l.contains("closed")), "{}", i.deck);
    assert!(lost(&i, "shape"), "a cloud is drawn as a rectangle and said so");
}

/// A custom shape of 200 by 200 pixels at `(x, y)` with a 100 by 100 path made of the given square contours, each
/// `(left, top, side, reversed)` in path units.
fn squares(id: u32, (x, y): (u32, u32), contours: &[(u32, u32, u32, bool)]) -> String {
    let contour = |&(l, t, s, reversed): &(u32, u32, u32, bool)| {
        let mut corners = [(l, t), (l + s, t), (l + s, t + s), (l, t + s)];
        if reversed {
            corners.reverse();
        }
        let [first, rest @ ..] = corners;
        let lines: String = rest.iter().map(|(px, py)| format!(r#"<a:lnTo><a:pt x="{px}" y="{py}"/></a:lnTo>"#)).collect();
        format!(r#"<a:moveTo><a:pt x="{}" y="{}"/></a:moveTo>{lines}<a:close/>"#, first.0, first.1)
    };
    let path: String = contours.iter().map(contour).collect();
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="ring {id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="100" h="100">{path}</a:path></a:pathLst></a:custGeom><a:solidFill><a:srgbClr val="E8590C"/></a:solidFill></p:spPr></p:sp>"#,
        x * 6350,
        y * 6350
    )
}

#[test]
fn the_holes_of_a_free_form_outline_stay_empty() {
    // Left: a frame whose hole is wound the other way, as Google Slides writes it. Middle: the hole wound the same way,
    // which PowerPoint also leaves empty. Next: a frame with a hole and a square standing in the hole. Last: four holes in
    // one frame, each cut into it on its own.
    let shapes = [
        squares(2, (100, 100), &[(0, 0, 100, false), (25, 25, 50, true)]),
        squares(3, (400, 100), &[(0, 0, 100, false), (25, 25, 50, false)]),
        squares(4, (700, 100), &[(0, 0, 100, false), (10, 10, 80, true), (40, 40, 20, false)]),
        squares(5, (1000, 100), &[(0, 0, 100, false), (10, 10, 35, true), (55, 10, 35, true), (10, 55, 35, true), (55, 55, 35, true)]),
    ];
    let i = imported(&package(&shapes.concat(), "", None));
    let files: HashMap<String, Vec<u8>> = [("t-brand.tela".to_string(), i.brand.clone().into_bytes())].into();
    let mut fonts = FontSet::new();
    let compiled = compile(&i.deck, &files, &mut fonts);
    let pixels = mango_tela::png::pixmap(&compiled.pages[0], &fonts, 1.0).expect("the page is drawn");
    let orange = |x: u32, y: u32| {
        let p = pixels.pixel(x, y).expect("a pixel of the page");
        (p.red(), p.green(), p.blue()) == (0xE8, 0x59, 0x0C)
    };
    for left in [100, 400, 700, 1000] {
        assert!(orange(left + 10, 110), "the frame at {left} is drawn: {}", i.deck);
    }
    assert!(!orange(200, 200), "the hole of the first frame is empty: {}", i.deck);
    assert!(!orange(500, 200), "the hole of the second frame is empty: {}", i.deck);
    assert!(!orange(760, 200), "between the frame and the square the hole is empty: {}", i.deck);
    assert!(orange(800, 200), "the square in the hole is drawn: {}", i.deck);
    for (x, y) in [(1060, 160), (1140, 160), (1060, 240), (1140, 240)] {
        assert!(!orange(x, y), "the hole at {x}, {y} is empty: {}", i.deck);
    }
    assert!(orange(1100, 200) && orange(1100, 160) && orange(1060, 200), "the bars between the holes are drawn: {}", i.deck);
}

#[test]
fn what_cannot_be_drawn_is_a_labelled_frame_and_a_loss() {
    let chart = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="635000" y="635000"/><a:ext cx="3175000" cy="1905000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId9"/></a:graphicData></a:graphic></p:graphicFrame>"#;
    let hidden = r#"<p:sp><p:nvSpPr><p:cNvPr id="5" name="h" hidden="1"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="635000" cy="635000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></p:spPr></p:sp>"#;
    let i = imported(&package(&format!("{chart}{hidden}"), "", None));
    assert!(i.deck.contains(r#"text "chart""#) && i.deck.contains("stack w 500 h 300"), "{}", i.deck);
    assert!(near(placed(&i, "stack w 500"), (100.0, 100.0, 500.0, 300.0)), "{}", i.deck);
    assert!(!i.deck.contains("#FF0000"), "a hidden shape is not drawn: {}", i.deck);
    let loss = i.losses.iter().find(|l| l.what == "chart").expect("the chart is reported");
    assert_eq!((loss.slide, loss.kind), (1, LossKind::Dropped));
}

#[test]
fn autofit_scales_the_text_and_spacing_sets_the_leading() {
    let text = r#"<p:txBody><a:bodyPr><a:normAutofit fontScale="50000"/></a:bodyPr><a:lstStyle/><a:p><a:pPr><a:lnSpc><a:spcPct val="150000"/></a:lnSpc></a:pPr><a:r><a:rPr lang="en-US" sz="4000" spc="100"/><a:t>Shrunk</a:t></a:r></a:p></p:txBody>"#;
    let i = imported(&package(&sp(10, (0, 0, 600, 200), "", text), "", None));
    assert!(i.deck.contains("size 40"), "40 pt at half scale is 40 px: {}", i.deck);
    assert!(i.deck.contains("leading 1.8"), "{}", i.deck);
    assert!(i.deck.contains("tracking 0.05"), "1 pt of letter spacing at 40 px: {}", i.deck);
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tela-import-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temporary folder");
    dir
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pptx").join(name)).expect("a fixture")
}

/// The positions the pages lay the deck's elements at, by the line they come from.
fn boxes(i: &Imported) -> HashMap<usize, (f32, f32, f32, f32)> {
    let files: HashMap<String, Vec<u8>> = i.media.iter().cloned().chain([("t-brand.tela".to_string(), i.brand.clone().into_bytes())]).collect();
    let c = compile(&i.deck, &files, &mut FontSet::new());
    c.pages.iter().flat_map(|p| p.outline().0).map(|p| (p.line, p.bounds)).collect()
}

#[test]
fn the_python_pptx_deck_comes_in_with_its_shapes_where_they_were() {
    let i = imported(&fixture("python-pptx.pptx"));
    assert_eq!(i.slides, 6);
    assert!(i.deck.contains("Harbour Lights Quarterly") && i.deck.contains("Operations review, third quarter"), "{}", i.deck);
    assert!(i.deck.contains("notes \"Welcome everyone.\"") && i.deck.contains("notes \"Start with the fleet numbers.\""), "{}", i.deck);
    // 0.5 inch is 72 px: the blue box, the table and the first picture.
    assert!(near(placed(&i, "fill #1F4E79"), (72.0, 72.0, 432.0, 216.0)), "{}", i.deck);
    let (x, y, w, _) = placed(&i, "table [432, 216, 216]");
    assert!((x - 72.0).abs() < 3.0 && (y - 72.0).abs() < 3.0 && (w - 864.0).abs() < 3.0, "{}", i.deck);
    assert!(near(placed(&i, "image \"media/image1.png\""), (72.0, 504.0, 432.0, 288.0)), "{}", i.deck);
    assert!(i.deck.contains("rotate 30") && i.deck.contains("rotate 345"), "{}", i.deck);
    assert!(i.deck.contains("span \"twelve percent\" weight 700 color #C0392B"), "{}", i.deck);
    assert!(i.deck.contains("slide fill #F7F3EA"), "{}", i.deck);
    assert_eq!(i.media.len(), 1, "one picture file, shared");
}

#[test]
fn the_powerpoint_deck_comes_in_with_its_master_layout_and_placeholders() {
    let i = imported(&fixture("powerpoint.pptx"));
    assert_eq!(i.slides, 3);
    assert!(i.brand.contains("let accent1 = #1B6A6F") && i.brand.contains("deck page 1920 1080"), "{}", i.brand);
    assert!(i.brand.contains("def master_1()") && i.brand.contains("Harbour Lights"), "{}", i.brand);
    assert!(i.brand.contains("def layout_title_and_content()"), "{}", i.brand);
    assert!(i.deck.contains("notes \"Mention the second harbour.\""), "{}", i.deck);
    assert!(i.deck.contains("What changed") && i.deck.contains("Late trips fell to one in fifty"), "{}", i.deck);
    assert!(i.deck.contains("{slide_number}"), "{}", i.deck);
    assert!(i.deck.matches("list").count() >= 3, "the bullets are lists, nested by level: {}", i.deck);
    assert!(i.deck.contains("marker number"), "{}", i.deck);
    assert!(i.deck.contains("table [480, 240, 240]"), "{}", i.deck);
    assert!(lost(&i, "font"), "Georgia and Segoe UI are mapped and said so");
}

#[test]
fn the_command_line_writes_the_deck_the_library_and_the_pictures() {
    let dir = folder("cli");
    let tela = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_tela")).args(args).current_dir(&dir).output().expect("tela runs");
    std::fs::write(dir.join("harbour.pptx"), fixture("python-pptx.pptx")).unwrap();
    let out = tela(&["import", "harbour.pptx", "-o", "out"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(dir.join("out/harbour.tela").exists() && dir.join("out/harbour-brand.tela").exists() && dir.join("out/media/image1.png").exists());
    assert!(String::from_utf8_lossy(&out.stderr).contains("approximated: font"), "{}", String::from_utf8_lossy(&out.stderr));
    let check = tela(&["check", "out/harbour.tela"]);
    assert!(check.status.success(), "the imported deck checks clean: {}", String::from_utf8_lossy(&check.stdout));

    let json = tela(&["import", "harbour.pptx", "-o", "again", "--json"]);
    let report: serde_json::Value = serde_json::from_slice(&json.stderr).expect("JSON on stderr");
    assert_eq!(report["slides"], 6);
    assert!(report["losses"].as_array().is_some_and(|l| l.iter().any(|e| e["what"] == "font" && e["kind"] == "approximated" && e["slide"] == 0)), "{report}");

    std::fs::write(dir.join("bad.pptx"), b"not a zip").unwrap();
    let bad = tela(&["import", "bad.pptx"]);
    assert!(!bad.status.success());
    assert!(!dir.join("bad").exists(), "nothing is written for a file that is not a deck");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_command_line_writes_a_tidy_deck_that_checks_clean() {
    let dir = folder("tidy-cli");
    let tela = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_tela")).args(args).current_dir(&dir).output().expect("tela runs");
    std::fs::write(dir.join("harbour.pptx"), fixture("python-pptx.pptx")).unwrap();
    let out = tela(&["import", "harbour.pptx", "-o", "out", "--tidy"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(dir.join("out/harbour.tela").exists() && dir.join("out/media/image1.png").exists());
    let check = tela(&["check", "out/harbour.tela"]);
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stdout));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_layout_that_maps_the_colours_differently_changes_what_its_slides_get() {
    let ink = r#"<a:solidFill><a:schemeClr val="tx1"/></a:solidFill>"#;
    let plain = imported(&package(&sp(10, (0, 0, 100, 100), ink, ""), "", None));
    assert!(plain.deck.contains("fill dk1"), "{}", plain.deck);
    let dark = Extras { layout_tail: r#"<p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/></p:clrMapOvr>"#, ..Extras::default() };
    let inverted = imported(&package_with(&sp(10, (0, 0, 100, 100), ink, ""), "", None, dark));
    assert!(inverted.deck.contains("fill lt1"), "tx1 is the light colour under this layout: {}", inverted.deck);
}

#[test]
fn glyphs_the_built_in_fonts_lack_are_the_nearest_they_have_and_it_is_said() {
    let pairs = [('⚬', '◦'), ('➢', '►'), ('➤', '►'), ('➔', '►'), ('✔', '✓'), ('✘', '✗'), ('❑', '□'), ('✪', '★'), ('✦', '◆'), ('☑', '✓')];
    let words: String = pairs.iter().map(|(from, _)| format!("{from} ")).collect();
    let item = format!(r#"<a:p><a:pPr marL="342900" indent="-342900"><a:buFont typeface="Arial"/><a:buChar char="➢"/></a:pPr>{}</a:p>"#, run(&words, ""));
    let i = imported(&package(&sp(10, (0, 0, 800, 100), "", &body(&item)), "", None));
    for (from, to) in pairs {
        assert!(!i.deck.contains(from), "{from} is gone: {}", i.deck);
        assert!(i.deck.contains(to), "{to} stands for {from}: {}", i.deck);
        assert!(i.losses.iter().any(|l| l.what == "glyph" && l.detail.starts_with(from)), "{from} is listed: {:?}", i.losses);
    }
    assert!(i.deck.contains("marker \"►\""), "the bullet too: {}", i.deck);
    assert!(!i.diagnostics.iter().any(|d| d.message.contains("empty box")), "{:?}", i.diagnostics);
}

#[test]
fn bullets_from_a_symbol_font_are_round_bullets() {
    let item = |bullet: &str| format!(r#"<a:p><a:pPr marL="342900" indent="-342900">{bullet}</a:pPr>{}</a:p>"#, run("Item", ""));
    let wingdings = item(r#"<a:buFont typeface="Wingdings"/><a:buChar char="&#167;"/>"#);
    let i = imported(&package(&sp(10, (0, 0, 400, 100), "", &body(&wingdings)), "", None));
    assert!(i.deck.contains("marker \"•\""), "{}", i.deck);
    assert!(lost(&i, "symbol bullet"), "and it is said");
}

#[test]
fn a_smartart_diagram_is_kept_as_the_shapes_powerpoint_drew_for_it() {
    let frame = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Diagram"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="635000" y="635000"/><a:ext cx="6350000" cy="1905000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram"><dgm:relIds xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" r:dm="rId5" r:lo="rId6" r:qs="rId7" r:cs="rId8"/></a:graphicData></a:graphic></p:graphicFrame>"#;
    let data = r#"<dgm:dataModel xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:extLst><a:ext uri="http://schemas.microsoft.com/office/drawing/2008/diagram"><dsp:dataModelExt xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" relId="rId9" minVer="http://schemas.openxmlformats.org/drawingml/2006/diagram"/></a:ext></dgm:extLst></dgm:dataModel>"#;
    // One box, turned a quarter with its text turned back, as PowerPoint writes the bar of a list diagram.
    let drawing = r#"<dsp:drawing xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>
<dsp:sp modelId="{1}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm rot="5400000"><a:off x="1587500" y="-317500"/><a:ext cx="635000" cy="3175000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="808080"/></a:solidFill></dsp:spPr><dsp:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="2000"/><a:t>Step one</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm rot="-5400000"><a:off x="0" y="0"/><a:ext cx="635000" cy="3175000"/></dsp:txXfrm></dsp:sp></dsp:spTree></dsp:drawing>"#;
    let extras = Extras {
        parts: vec![("ppt/diagrams/data1.xml", data.to_string()), ("ppt/diagrams/drawing1.xml", drawing.to_string())],
        slide_rels: vec![("rId5", "diagramData", "../diagrams/data1.xml"), ("rId9", "diagramDrawing", "../diagrams/drawing1.xml")],
        ..Extras::default()
    };
    let i = imported(&package_with(frame, "", None, extras));
    // The bar is 100 px tall and 500 wide on the page: the quarter turn is undone, not left to turn the text.
    assert!(i.deck.contains("stack w 500 h 100 fill accent3") && !i.deck.contains("rotate"), "{}", i.deck);
    assert!(near(placed(&i, "fill accent3"), (150.0, 250.0, 500.0, 100.0)), "{}", i.deck);
    assert!(i.deck.contains(r#"text "Step one""#), "{}", i.deck);
    assert!(lost(&i, "SmartArt"), "and it says the diagram is no longer one");
}

/// A filled box at pixels `(x, y, w, h)`.
fn rect(id: u32, b: (u32, u32, u32, u32), color: &str) -> String {
    sp(id, b, &format!(r#"<a:solidFill><a:srgbClr val="{color}"/></a:solidFill>"#), "")
}

/// A text box at pixels `(x, y, w, h)` with no insets.
fn label(id: u32, b: (u32, u32, u32, u32), words: &str) -> String {
    sp(id, b, "", &format!(r#"<p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0"/><a:lstStyle/><a:p>{}</a:p></p:txBody>"#, run(words, r#"sz="2400""#)))
}

#[test]
fn shapes_placed_one_under_another_become_a_column_with_its_gap() {
    let shapes = format!("{}{}{}", rect(10, (120, 100, 400, 100), "E8590C"), rect(11, (120, 240, 400, 100), "1B6A6F"), rect(12, (120, 380, 400, 100), "223344"));
    let i = imported(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 0, "{}", i.deck);
    assert!(i.deck.contains("slide padding 100 120 gap 40"), "the margins and the gap are the slide's: {}", i.deck);
    assert!(near(placed(&i, "fill accent2"), (120.0, 240.0, 400.0, 100.0)), "{}", i.deck);
    assert!(near(placed(&i, "fill dk2"), (120.0, 380.0, 400.0, 100.0)), "{}", i.deck);
}

#[test]
fn shapes_side_by_side_become_a_row_and_nearer_ones_go_together() {
    // Two pairs 20 px apart, the pairs 200 px apart: a row of two rows.
    let shapes = format!(
        "{}{}{}{}",
        rect(10, (100, 100, 200, 200), "E8590C"),
        rect(11, (320, 100, 200, 200), "E8590C"),
        rect(12, (720, 100, 200, 200), "1B6A6F"),
        rect(13, (940, 100, 200, 200), "1B6A6F")
    );
    let i = imported(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 0, "{}", i.deck);
    assert!(i.deck.contains("row gap 200") && i.deck.matches("row gap 20\n").count() == 2, "{}", i.deck);
    assert!(near(placed(&i, "fill accent2"), (720.0, 100.0, 200.0, 200.0)), "{}", i.deck);
}

#[test]
fn a_box_with_shapes_on_it_holds_them() {
    let shapes = format!("{}{}{}", rect(10, (200, 200, 600, 400), "EEE8DD"), label(11, (260, 260, 480, 60), "Revenue"), label(12, (260, 340, 480, 60), "Up a third"));
    let i = imported(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 0, "{}", i.deck);
    let card = i.deck.lines().position(|l| l.trim_start().starts_with("stack w 600 h 400")).expect("the box holds the texts");
    let below: Vec<&str> = i.deck.lines().skip(card + 1).take(4).collect();
    assert!(below[0].contains("rect w 600 h 400 fill lt2") && below[1].trim_start().starts_with("column padding 60"), "{}", i.deck);
    let (x, y, ..) = placed(&i, "text \"Up a third\"");
    assert!((x - 260.0).abs() < 3.0 && (y - 340.0).abs() < 3.0, "{}", i.deck);
}

#[test]
fn a_shape_that_crosses_others_stays_where_it_was_and_is_drawn_in_its_order() {
    // A band behind, a badge across its edge, a box in front of the badge: the badge keeps its place and comes
    // between the two.
    let shapes = format!("{}{}{}", rect(10, (100, 100, 800, 200), "EEE8DD"), rect(11, (850, 250, 100, 100), "E8590C"), rect(12, (100, 340, 900, 200), "1B6A6F"));
    let i = imported(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 1, "only the badge: {}", i.deck);
    let line = |needle: &str| i.deck.lines().position(|l| l.contains(needle)).expect("drawn");
    assert!(line("fill lt2") < line("fill accent1") && line("fill accent1") < line("fill accent2"), "{}", i.deck);
    assert!(near(placed(&i, "fill accent1"), (850.0, 250.0, 100.0, 100.0)), "{}", i.deck);
}

/// The examples folder: each file by its path, one folder deep.
fn example_files() -> HashMap<String, Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let mut files = HashMap::new();
    for entry in std::fs::read_dir(&root).expect("the examples").flatten() {
        let path = entry.path();
        if path.is_file() {
            files.insert(entry.file_name().to_string_lossy().to_string(), std::fs::read(&path).expect("a file"));
        }
        if path.is_dir() {
            for e in std::fs::read_dir(&path).expect("a folder").flatten() {
                files.insert(format!("{}/{}", entry.file_name().to_string_lossy(), e.file_name().to_string_lossy()), std::fs::read(e.path()).expect("a file"));
            }
        }
    }
    files
}

#[test]
fn an_example_written_to_powerpoint_and_read_back_keeps_its_texts_where_they_were() {
    let files = example_files();
    let src = String::from_utf8(files["ostrica-talk.tela"].clone()).expect("UTF-8");
    let mut fonts = FontSet::new();
    let original = compile(&src, &files, &mut fonts);
    let bytes = mango_tela::pptx::document(&original, &fonts, &mango_tela::pptx::Options::default()).expect("a package").bytes;
    let i = imported(&bytes);
    assert!(ats(&i.deck) * 5 < i.deck.lines().filter(|l| !l.trim().is_empty()).count(), "most of the deck is in rows and columns: {}", i.deck);
    let back = compile(&i.deck, &i.media.iter().cloned().chain([("t-brand.tela".to_string(), i.brand.clone().into_bytes())]).collect::<HashMap<String, Vec<u8>>>(), &mut fonts);
    for (n, (was, now)) in original.pages.iter().zip(&back.pages).enumerate() {
        let now = now.outline().1;
        for w in was.outline().1.iter().filter(|w| !w.text.trim().is_empty()) {
            let found = now.iter().find(|o| o.text == w.text).unwrap_or_else(|| panic!("slide {}: {:?} is missing", n + 1, w.text));
            assert!((found.bounds.0 - w.bounds.0).abs() < 3.0 && (found.bounds.1 - w.bounds.1).abs() < 3.0, "slide {}: {:?} at {:?}, was at {:?}\n{}", n + 1, w.text, found.bounds, w.bounds, i.deck);
        }
    }
}

#[test]
fn a_free_form_box_is_a_rect_and_an_outline_without_fill_closes() {
    let shape = |id: u32, x: u32, path: &str, looks: &str| format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="f"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="635000"/><a:ext cx="2540000" cy="1270000"/></a:xfrm><a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst>{path}</a:pathLst></a:custGeom>{looks}</p:spPr></p:sp>"#, x * 6350);
    // 400 by 200 pixels with corners of 20, as PowerPoint writes a rounded box it has turned into a free form.
    let arc = |x: u32, y: u32, st: i64| format!(r#"<a:lnTo><a:pt x="{x}" y="{y}"/></a:lnTo><a:arcTo wR="20" hR="20" stAng="{}" swAng="5400000"/>"#, st * 60_000);
    let round = format!(r#"<a:path w="400" h="200"><a:moveTo><a:pt x="20" y="0"/></a:moveTo>{}{}{}{}<a:close/></a:path>"#, arc(380, 0, 270), arc(400, 180, 0), arc(20, 200, 90), arc(0, 20, 180));
    let triangle = r#"<a:path w="10" h="10"><a:moveTo><a:pt x="0" y="10"/></a:moveTo><a:lnTo><a:pt x="5" y="0"/></a:lnTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo><a:close/></a:path>"#;
    let fill = r#"<a:solidFill><a:srgbClr val="E8590C"/></a:solidFill>"#;
    let outline = r#"<a:noFill/><a:ln w="12700"><a:solidFill><a:srgbClr val="1B6A6F"/></a:solidFill></a:ln>"#;
    let i = imported(&package(&format!("{}{}", shape(10, 100, &round, fill), shape(11, 700, triangle, outline)), "", None));
    assert!(i.deck.contains("rect w 400 h 200 fill accent1 radius 20"), "{}", i.deck);
    assert!(i.deck.contains("poly [[0,1],[0.5,0],[1,1],[0,1]]") && !i.deck.contains("closed"), "back to its first point, not filled: {}", i.deck);
}

#[test]
fn cards_under_a_title_are_columns_in_a_row() {
    // A title over three cards, each a box over its caption: the cards are columns, not rows of boxes and captions.
    let mut shapes = label(1, (100, 100, 1500, 60), "Three steps");
    for (k, x) in [100u32, 700, 1300].iter().enumerate() {
        let id = 10 + k as u32 * 2;
        shapes.push_str(&rect(id, (*x, 300, 300, 300), "E8590C"));
        shapes.push_str(&label(id + 1, (*x, 640, 300, 60), "Step"));
    }
    let i = imported(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 0, "{}", i.deck);
    let row = i.deck.lines().position(|l| l.trim_start().starts_with("row gap 300")).expect("the cards side by side");
    assert!(i.deck.lines().nth(row + 1).is_some_and(|l| l.trim_start().starts_with("column gap 40")), "each card a column: {}", i.deck);
}

#[test]
fn texts_whose_boxes_run_into_each_other_are_a_pair_in_a_stack() {
    // The boxes overlap by 10 pixels, the words do not: a stack as tall as the two, the second at its bottom.
    let shapes = format!("{}{}", label(1, (100, 100, 800, 60), "Title"), label(2, (100, 150, 800, 60), "Subtitle"));
    let i = imported(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 0, "{}", i.deck);
    assert!(i.deck.contains("stack h 108") && i.deck.contains("place bottom") && !i.deck.contains("gap -"), "{}", i.deck);
    let (_, y, ..) = placed(&i, "text \"Subtitle\"");
    assert!((y - 150.0).abs() < 3.0, "{}", i.deck);
}

/// A grey PNG of `w` by `h` pixels.
fn png_bytes(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&vec![128u8; (w * h * 3) as usize]).unwrap();
    out
}

fn with_picture(shapes: &str, (w, h): (u32, u32)) -> Imported {
    let extras = Extras { blobs: vec![("ppt/media/face.png", png_bytes(w, h))], slide_rels: vec![("rId3", "image", "../media/face.png")], ..Extras::default() };
    imported(&package_with(shapes, "", None, extras))
}

#[test]
fn a_picture_cropped_on_all_sides_shows_only_what_is_kept() {
    // A 160 by 90 photo of which a fifth across and a fifth down is kept, in a 100 by 100 frame, cut on every side
    // by the same amount: the frame shows that part, not the middle of the whole photo.
    let pic = |id: u32, x: u32, prst: &str| {
        format!(
            r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="p"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId3"/><a:srcRect l="40000" t="40000" r="40000" b="40000"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="{}" y="635000"/><a:ext cx="635000" cy="635000"/></a:xfrm><a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#,
            x * 6350
        )
    };
    let i = with_picture(&format!("{}{}", pic(10, 100, "rect"), pic(11, 400, "ellipse")), (160, 90));
    // The whole photo is five times a 100 pixel frame, its left and top at minus two frames.
    assert_eq!(i.deck.matches("at -200 -200 w 500 h 500").count(), 2, "{}", i.deck);
    assert!(i.deck.contains("clip radius 50"), "the round one is cut to its circle: {}", i.deck);
    assert!(!lost(&i, "picture proportions"), "{:?}", i.losses);
}

#[test]
fn a_picture_filling_a_circle_is_placed_by_its_fill_rectangle_and_cut_to_the_circle() {
    // The photo is stretched over a rectangle that reaches half a width left of the shape, a whole width to the right
    // and half a height below it: it lands at -100 0 with 500 by 300 pixels, and only the circle shows.
    let fill = r#"<a:blipFill rotWithShape="1"><a:blip r:embed="rId3"/><a:stretch><a:fillRect l="-50000" t="0" r="-100000" b="-50000"/></a:stretch></a:blipFill>"#;
    let free = r#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="l" t="t" r="r" b="b"/><a:pathLst><a:path w="5781360" h="5518089"><a:moveTo><a:pt x="2890680" y="4414"/></a:moveTo><a:cubicBezTo><a:pt x="1903611" y="0"/><a:pt x="989627" y="524062"/><a:pt x="494813" y="1378160"/></a:cubicBezTo><a:cubicBezTo><a:pt x="0" y="2232259"/><a:pt x="0" y="3285829"/><a:pt x="494813" y="4139928"/></a:cubicBezTo><a:cubicBezTo><a:pt x="989627" y="4994026"/><a:pt x="1903611" y="5518088"/><a:pt x="2890680" y="5513674"/></a:cubicBezTo><a:cubicBezTo><a:pt x="3877749" y="5518088"/><a:pt x="4791733" y="4994026"/><a:pt x="5286547" y="4139928"/></a:cubicBezTo><a:cubicBezTo><a:pt x="5781360" y="3285829"/><a:pt x="5781360" y="2232259"/><a:pt x="5286547" y="1378161"/></a:cubicBezTo><a:cubicBezTo><a:pt x="4791733" y="524062"/><a:pt x="3877749" y="0"/><a:pt x="2890680" y="4414"/></a:cubicBezTo><a:close/></a:path></a:pathLst></a:custGeom>"#;
    let preset = r#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#;
    let shape = |id: u32, x: u32, geom: &str| {
        format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="f"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="635000"/><a:ext cx="1270000" cy="1270000"/></a:xfrm>{geom}{fill}<a:ln><a:noFill/></a:ln></p:spPr></p:sp>"#, x * 6350)
    };
    let i = with_picture(&format!("{}{}", shape(10, 100, free), shape(11, 500, preset)), (100, 100));
    assert_eq!(i.deck.matches("at -100 0 w 500 h 300").count(), 2, "{}", i.deck);
    assert_eq!(i.deck.matches("radius 100 clip").count(), 2, "both are cut to a circle: {}", i.deck);
    assert!(!lost(&i, "picture fill"), "{:?}", i.losses);
}

#[test]
fn a_bottom_anchored_text_does_not_hold_the_caption_whose_box_runs_into_it() {
    // A big number anchored at the bottom of its box and a caption starting inside that box: two texts, not a box
    // with a text on it, so the caption stays below the number.
    let big = sp(1, (100, 100, 800, 140), "", &format!(r#"<p:txBody><a:bodyPr wrap="square" anchor="b" lIns="0" tIns="0" rIns="0" bIns="0"/><a:lstStyle/><a:p>{}</a:p></p:txBody>"#, run("185,244", r#"sz="6000" b="1""#)));
    let caption = label(2, (100, 190, 800, 60), "And a lot of users");
    let i = imported(&package(&format!("{big}{caption}"), "", None));
    assert!(!i.deck.contains("stack w 800 h 140\n"), "the number holds nothing: {}", i.deck);
    let (x, y, ..) = placed(&i, "text \"And a lot of users\"");
    assert!((x - 100.0).abs() < 3.0 && (y - 190.0).abs() < 3.0, "the caption keeps its place: {}", i.deck);
    let (x, y, w, h) = placed(&i, "valign bottom");
    assert!(near((x, y, w, h), (100.0, 100.0, 800.0, 140.0)), "the number keeps its box: {}", i.deck);
}

fn tidied(bytes: &[u8]) -> Imported {
    let i = import::import_with(bytes, "t", import::Options { tidy: true }).expect("the package imports");
    let errors: Vec<_> = i.diagnostics.iter().filter(|d| !d.warning).collect();
    assert!(errors.is_empty(), "the deck compiles: {errors:?}\n{}", i.deck);
    i
}

/// Whether a line writes a number with a fractional part, not counting what is inside quotes.
fn has_decimal(line: &str) -> bool {
    let bare: String = line.split('"').step_by(2).collect();
    bare.as_bytes().windows(3).any(|w| w[0].is_ascii_digit() && w[1] == b'.' && w[2].is_ascii_digit())
}

/// A group of 200 by 200 pixels at `(x, y)`: a box across the middle and a free-form triangle through it.
fn icon(id: u32, (x, y): (u32, u32)) -> String {
    let e = |v: u32| v * 6350;
    let xfrm = format!(r#"<a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/>"#, e(x), e(y), e(200), e(200));
    let bar = format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{}" name="bar"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="E8590C"/></a:solidFill></p:spPr></p:sp>"#, id + 1, e(x), e(y + 50), e(200), e(100));
    let triangle = format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{}" name="tri"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="100" h="200"><a:moveTo><a:pt x="0" y="200"/></a:moveTo><a:lnTo><a:pt x="50" y="0"/></a:lnTo><a:lnTo><a:pt x="100" y="200"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom><a:solidFill><a:srgbClr val="1B6A6F"/></a:solidFill></p:spPr></p:sp>"#, id + 2, e(x + 50), e(y), e(100), e(200));
    format!(r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{id}" name="icon"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm>{xfrm}<a:chOff x="{}" y="{}"/><a:chExt cx="{}" cy="{}"/></a:xfrm></p:grpSpPr>{bar}{triangle}</p:grpSp>"#, e(x), e(y), e(200), e(200))
}

#[test]
fn a_tidy_drawing_is_a_picture_with_a_transparent_background_and_the_same_drawing_is_one_file() {
    let shapes = format!("{}{}", icon(10, (100, 100)), icon(20, (700, 400)));
    let bytes = package(&shapes, "", None);
    let exact = imported(&bytes);
    assert!(exact.deck.contains("poly ["), "the exact import draws it with a poly: {}", exact.deck);
    assert!(exact.media.is_empty());

    let i = tidied(&bytes);
    assert!(!i.deck.contains("poly") && !i.brand.contains("poly"), "{}", i.deck);
    assert_eq!(i.deck.matches(r#"image "media/drawing-1-1.png" "#).count(), 2, "one file for two alike: {}", i.deck);
    assert_eq!(i.media.iter().filter(|(name, _)| name.starts_with("media/drawing-")).count(), 1);
    assert!(near(placed(&i, "drawing-1-1.png"), (100.0, 100.0, 200.0, 200.0)), "the first is where the group was: {}", i.deck);

    let (_, data) = i.media.iter().find(|(name, _)| name == "media/drawing-1-1.png").expect("the picture");
    let mut reader = png::Decoder::new(std::io::Cursor::new(data)).read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut pixels).expect("pixels");
    assert_eq!((info.width, info.height), (400, 400), "twice its size");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    let alpha = |x: usize, y: usize| pixels[(y * 400 + x) * 4 + 3];
    assert_eq!(alpha(2, 2), 0, "the page behind it is not in the picture");
    assert_eq!(alpha(200, 200), 255, "the drawing is");
}

#[test]
fn a_tidy_slide_has_no_more_overlaps_unreadable_texts_texts_off_the_page_or_warnings_than_the_exact_one() {
    // Per slide: (overlaps, low contrast, off the page, warnings) as the score and the compiler count them; a text
    // that does not stand out is both a low contrast and a warning, so those two are added.
    let faults = |i: &Imported| -> Vec<(usize, usize, usize, usize)> {
        let files: HashMap<String, Vec<u8>> = i.media.iter().cloned().chain([("t-brand.tela".to_string(), i.brand.clone().into_bytes())]).collect();
        let mut fonts = FontSet::new();
        let c = compile(&i.deck, &files, &mut fonts);
        let report = mango_tela::score::score(&c, &fonts);
        let warnings = |slide: usize| c.diagnostics.iter().filter(|d| d.warning && d.line > 0 && i.deck.lines().take(d.line).filter(|l| l.starts_with("// Slide")).count() == slide).count();
        report.slides.iter().enumerate().map(|(k, s)| (s.overlaps, s.low_contrast, s.off_page, warnings(k + 1))).collect()
    };
    for name in ["python-pptx.pptx", "powerpoint.pptx"] {
        let bytes = fixture(name);
        let (exact, tidy) = (imported(&bytes), tidied(&bytes));
        for (k, (t, e)) in faults(&tidy).into_iter().zip(faults(&exact)).enumerate() {
            assert!(t.0 <= e.0 && t.2 <= e.2 && t.1 + t.3 <= e.1 + e.3, "{name}, slide {}: tidy {t:?}, exact {e:?}\n{}", k + 1, tidy.deck);
        }
    }
}

#[test]
fn a_tidy_slide_is_in_whole_numbers_with_the_insets_folded_into_the_texts_and_near_edges_made_one() {
    // Three texts of a column with the insets PowerPoint gives them, at fractions of a pixel, one of them 2 pixels to
    // the right and one 1 pixel.
    let text = |id: u32, x: f64, y: f64, words: &str| {
        let e = |v: f64| (v * 6350.0) as u32;
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="T{id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p>{}</a:p></p:txBody></p:sp>"#,
            e(x),
            e(y),
            e(800.4),
            e(90.6),
            run(words, r#"sz="2400""#)
        )
    };
    let shapes = format!("{}{}{}", text(10, 100.4, 100.2, "First"), text(11, 102.4, 220.3, "Second"), text(12, 101.4, 339.8, "Third"));
    let bytes = package(&shapes, "", None);
    let exact = imported(&bytes);
    assert!(exact.deck.lines().any(has_decimal) && exact.deck.contains("padding 7.2 14.4"), "the exact import copies the insets and the fractions: {}", exact.deck);

    let i = tidied(&bytes);
    assert_eq!(ats(&i.deck), 0, "{}", i.deck);
    assert!(!i.deck.lines().any(|l| l.contains("text ") && l.contains("padding")), "the texts have none of PowerPoint's insets: {}", i.deck);
    assert!(!i.deck.lines().any(has_decimal), "{}", i.deck);
    assert_eq!(i.deck.lines().filter(|l| l.starts_with("  text ")).count(), 3, "the three texts follow one another on the slide, on one edge: {}", i.deck);
    let (x, y, ..) = placed(&i, "text \"First\"");
    assert!((x - 114.8).abs() < 1.5 && (y - 107.4).abs() < 1.5, "the text is where its words were: {}", i.deck);
}

/// The line of the deck that contains `needle`, without its indentation, and how many levels deep it is written.
fn line_with<'a>(i: &'a Imported, needle: &str) -> (&'a str, usize) {
    let l = i.deck.lines().find(|l| l.contains(needle)).unwrap_or_else(|| panic!("no line with {needle}:\n{}", i.deck));
    (l.trim_start(), (l.len() - l.trim_start().len()) / 2)
}

/// A text box at pixels `(x, y, w, h)` with no insets, its words `sz` hundredths of a point high.
fn sized(id: u32, b: (u32, u32, u32, u32), words: &str, sz: u32) -> String {
    sp(id, b, "", &format!(r#"<p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0"/><a:lstStyle/><a:p>{}</a:p></p:txBody>"#, run(words, &format!(r#"sz="{sz}""#))))
}

#[test]
fn a_tidy_shape_out_of_the_flow_hangs_from_the_slide_or_from_the_box_it_lies_in() {
    // A card with a text on it. A badge across the card's edge belongs to no box. A dot lies wholly inside the card, over
    // the text's box, so it cannot be in the flow with the text and belongs to the card.
    let shapes = format!("{}{}{}{}", rect(10, (100, 100, 800, 500), "EEE8DD"), label(11, (140, 140, 500, 60), "Revenue"), rect(12, (800, 450, 200, 200), "E8590C"), rect(13, (600, 150, 100, 100), "1B6A6F"));
    let i = tidied(&package(&shapes, "", None));
    let (badge, depth) = line_with(&i, "fill accent1");
    assert!(depth == 1 && badge.contains("at 800 450 w 200 h 200"), "the badge hangs from the slide: {}", i.deck);
    let (dot, depth) = line_with(&i, "fill accent2");
    assert!(depth >= 2 && dot.contains("at 500 50 w 100 h 100"), "the dot hangs from the card, from its corner: {}", i.deck);
    assert!(near(placed(&i, "fill accent1"), (800.0, 450.0, 200.0, 200.0)), "{}", i.deck);
    assert!(near(placed(&i, "fill accent2"), (600.0, 150.0, 100.0, 100.0)), "{}", i.deck);
    let line = |needle: &str| i.deck.lines().position(|l| l.contains(needle)).expect("drawn");
    assert!(line("fill lt2") < line("fill accent1"), "the badge is drawn over the card: {}", i.deck);
}

#[test]
fn a_title_crossed_by_two_rules_stays_in_the_flow_and_the_rules_are_what_leave_it() {
    // The words of the title run across two thin rules that hold nothing: the rules are the decoration, so they are the
    // ones placed with `at`, behind the title, though they are two and the title only one.
    let title = sized(1, (100, 200, 900, 96), "Quarterly results", 6000);
    let shapes = format!("{}{}{}{}", rect(10, (0, 250, 1920, 10), "EEE8DD"), rect(11, (0, 270, 1920, 10), "EEE8DD"), title, label(12, (100, 500, 900, 60), "Body"));
    let i = tidied(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 2, "{}", i.deck);
    let rules: Vec<_> = i.deck.lines().filter(|l| l.contains("fill lt2")).collect();
    assert!(rules.len() == 2 && rules.iter().all(|l| l.starts_with("  rect at 0 ")), "the rules hang from the slide: {}", i.deck);
    assert!(!line_with(&i, "text \"Quarterly results\"").0.contains(" at "), "the title is in the flow: {}", i.deck);
    let line = |needle: &str| i.deck.lines().position(|l| l.contains(needle)).expect("drawn");
    assert!(line("fill lt2") < line("Quarterly results"), "the rules are behind the title: {}", i.deck);
}

#[test]
fn cards_that_are_the_same_thing_are_written_the_same() {
    // Three cards a pixel or two apart in size, in the room the text has on them and in the gaps between them.
    let card = |id: u32, b: (u32, u32, u32, u32), text: (u32, u32), words: &str| format!("{}{}", rect(id, b, "EEE8DD"), label(id + 1, (text.0, text.1, 300, 50), words));
    let shapes = format!(
        "{}{}{}",
        card(10, (100, 300, 402, 200), (151, 340), "Revenue"),
        card(20, (620, 301, 400, 199), (671, 342), "Margin"),
        card(30, (1140, 300, 401, 200), (1191, 340), "Growth")
    );
    let i = tidied(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 0, "{}", i.deck);
    let same = |needle: &str| {
        let lines: Vec<&str> = i.deck.lines().filter(|l| l.contains(needle)).map(str::trim).collect();
        assert_eq!(lines.len(), 3, "{needle}: {}", i.deck);
        assert!(lines.iter().all(|l| *l == lines[0]), "{needle} is written the same three times: {lines:?}\n{}", i.deck);
    };
    same("fill lt2");
    assert_eq!(i.deck.lines().filter(|l| l.trim_start().starts_with("row gap ")).count(), 1, "one row with one gap: {}", i.deck);
    assert!(near(placed(&i, "text \"Growth\""), (1192.0, 340.0, 300.0, 58.0)), "{}", i.deck);
}

#[test]
fn a_text_beside_a_taller_one_is_placed_by_its_row_and_an_indented_one_by_its_own_padding() {
    // A caption beside a tall number, lower than its top: it keeps that distance in its own padding, no box around it pushes it down.
    let shapes = format!("{}{}", sized(1, (100, 100, 250, 140), "07", 8000), label(2, (400, 164, 600, 60), "Caption"));
    let i = tidied(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 0, "{}", i.deck);
    assert!(line_with(&i, "text \"Caption\"").0.contains("padding 64 0 0 0") && !i.deck.lines().any(|l| l.trim_start().starts_with("row padding") || l.trim_start().starts_with("column padding 0")), "{}", i.deck);
    let (x, y, ..) = placed(&i, "text \"Caption\"");
    assert!((x - 400.0).abs() < 3.0 && (y - 100.0).abs() < 3.0, "its box starts at the top of the row and its words 64 pixels down: {}", i.deck);

    // An indented text under a heading, with another heading after it: the text carries its own distance from the edge.
    let shapes = format!("{}{}{}", label(1, (100, 100, 900, 60), "Heading"), label(2, (140, 200, 600, 60), "Indented"), label(3, (100, 300, 900, 60), "Tail"));
    let i = tidied(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 0, "{}", i.deck);
    assert!(!i.deck.lines().any(|l| l.trim_start().starts_with("row ") || l.trim_start().starts_with("column padding 0")), "no box around it: {}", i.deck);
    assert!(line_with(&i, "text \"Indented\"").0.contains("padding 0 0 0 40"), "{}", i.deck);
    let (x, y, w, _) = placed(&i, "text \"Indented\"");
    assert!((x + 40.0 - 140.0).abs() < 3.0 && (y - 200.0).abs() < 3.0 && (w - 640.0).abs() < 3.0, "its box starts at the edge and its words 40 pixels in: {}", i.deck);

    // The same for a row of two texts: it keeps its distance in its own padding.
    let shapes = format!("{}{}{}{}", label(1, (100, 100, 900, 60), "Heading"), label(2, (140, 200, 200, 60), "Left"), label(3, (400, 200, 200, 60), "Right"), label(4, (100, 300, 900, 60), "Tail"));
    let i = tidied(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 0, "{}", i.deck);
    assert!(!i.deck.lines().any(|l| l.trim_start().starts_with("column padding 0")), "no box around it: {}", i.deck);
    assert!(line_with(&i, "row ").0.contains("padding 0 0 0 40"), "{}", i.deck);
    let (x, y, ..) = placed(&i, "text \"Right\"");
    assert!((x - 400.0).abs() < 3.0 && (y - 200.0).abs() < 3.0, "{}", i.deck);
}

#[test]
fn what_every_text_repeats_is_set_once_on_the_deck_line() {
    // Three texts in one colour and one line spacing: the deck line says so, and no text does.
    let text = |id: u32, y: u32, words: &str| {
        sp(
            id,
            (100, y, 900, 60),
            "",
            &format!(
                r#"<p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0"/><a:lstStyle/><a:p><a:pPr><a:lnSpc><a:spcPct val="140000"/></a:lnSpc></a:pPr><a:r><a:rPr lang="en-US" sz="2400"><a:solidFill><a:srgbClr val="1B6A6F"/></a:solidFill></a:rPr><a:t>{words}</a:t></a:r></a:p></p:txBody>"#
            ),
        )
    };
    let bytes = package(&format!("{}{}{}", text(1, 100, "One"), text(2, 300, "Two"), text(3, 500, "Three")), "", None);
    let exact = imported(&bytes);
    assert!(exact.deck.contains("color accent2") && exact.deck.contains("leading 1.68"), "the exact import repeats them on every text: {}", exact.deck);
    let i = tidied(&bytes);
    let deck_line = i.brand.lines().find(|l| l.starts_with("deck ")).expect("a deck line");
    assert!(deck_line.contains("color accent2") && deck_line.contains("leading 1.68") && deck_line.contains("size 48"), "{deck_line}");
    assert!(!i.deck.lines().any(|l| l.contains("color ") || l.contains("leading ") || l.contains("size ")), "{}", i.deck);
}

#[test]
fn a_turned_group_of_one_shape_is_that_shape_turned() {
    // A group of 300 by 100 turned a quarter, holding one box: the box, turned, where the group put it.
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="g"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm rot="5400000"><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/><a:chOff x="{}" y="{}"/><a:chExt cx="{}" cy="{}"/></a:xfrm></p:grpSpPr>{}</p:grpSp>"#,
        100 * 6350,
        100 * 6350,
        300 * 6350,
        100 * 6350,
        100 * 6350,
        100 * 6350,
        300 * 6350,
        100 * 6350,
        rect(11, (150, 120, 100, 30), "E8590C")
    );
    let bytes = package(&group, "", None);
    assert!(imported(&bytes).deck.contains("stack"), "the exact import keeps the group");
    let i = tidied(&bytes);
    assert!(!i.deck.contains("stack") && line_with(&i, "fill accent1").0.contains("rotate 90"), "{}", i.deck);
    assert!(near(placed(&i, "fill accent1"), (215.0, 85.0, 100.0, 30.0)), "{}", i.deck);
}

#[test]
fn a_text_anchored_in_a_taller_box_is_the_text_alone_where_its_words_are() {
    let centred = sp(1, (100, 100, 300, 300), "", &format!(r#"<p:txBody><a:bodyPr wrap="square" anchor="ctr" lIns="0" tIns="0" rIns="0" bIns="0"/><a:lstStyle/><a:p>{}</a:p></p:txBody>"#, run("7", r#"sz="4000""#)));
    let bytes = package(&centred, "", None);
    let exact = imported(&bytes);
    assert!(exact.deck.contains("valign middle"), "the exact import keeps the box: {}", exact.deck);
    let i = tidied(&bytes);
    assert!(!i.deck.contains("valign") && !i.deck.contains("stack"), "{}", i.deck);
    let ((_, was, ..), (_, is, ..)) = (placed(&exact, "text \"7\""), placed(&i, "text \"7\""));
    assert!((was - is).abs() < 3.0, "the words are where they were: {was} and {is}\n{}", i.deck);
}

#[test]
fn rows_of_cards_that_are_alike_are_a_grid_with_one_gap_across_and_one_down() {
    let card = |id: u32, (x, y, w, h): (u32, u32, u32, u32), words: &str| format!("{}{}", rect(id, (x, y, w, h), "EEE8DD"), label(id + 1, (x + 50, y + 40, 200, 50), words));
    let shapes = format!("{}{}{}{}", card(10, (100, 300, 400, 200), "One"), card(20, (560, 300, 401, 200), "Two"), card(30, (100, 540, 400, 199), "Three"), card(40, (560, 541, 400, 200), "Four"));
    let i = tidied(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 0, "{}", i.deck);
    assert!(i.deck.contains("grid 2 w 862 gap 41 60"), "{}", i.deck);
    let cards: Vec<&str> = i.deck.lines().filter(|l| l.contains("fill lt2")).map(str::trim).collect();
    assert!(cards.len() == 4 && cards.iter().all(|l| *l == cards[0]), "four cards written the same: {cards:?}\n{}", i.deck);
    assert!(near(placed(&i, "text \"Four\""), (610.0, 580.0, 200.0, 58.0)), "{}", i.deck);
}

#[test]
fn a_badge_on_the_corner_of_a_card_between_the_card_and_its_text_hangs_from_the_card() {
    // The badge is drawn over the card and under the long title that runs into it. Hung from the slide it would have to
    // come after the card and so over the title; it hangs from the card instead, over the card's fill and under the
    // text, and the text stays in the flow.
    let shapes = format!("{}{}{}", rect(10, (100, 100, 800, 500), "EEE8DD"), rect(11, (780, 80, 120, 120), "E8590C"), label(12, (140, 140, 700, 60), "A long title that runs under the badge"));
    let i = tidied(&package(&shapes, "", None));
    assert_eq!(ats(&i.deck), 1, "{}", i.deck);
    let (badge, depth) = line_with(&i, "fill accent1");
    assert!(depth >= 2 && badge.contains("at 680 -20 w 120 h 120"), "{}", i.deck);
    assert!(!line_with(&i, "A long title").0.contains(" at "), "{}", i.deck);
    let line = |needle: &str| i.deck.lines().position(|l| l.contains(needle)).expect("drawn");
    assert!(line("fill accent1") < line("A long title"), "{}", i.deck);
    assert!(near(placed(&i, "fill accent1"), (780.0, 80.0, 120.0, 120.0)), "{}", i.deck);
}

/// The weights each word of each page is drawn in.
fn word_weights(c: &mango_tela::Compiled, fonts: &FontSet) -> Vec<std::collections::BTreeMap<String, std::collections::BTreeSet<u16>>> {
    fn walk(n: &mango_tela::layout::Node, fonts: &FontSet, out: &mut std::collections::BTreeMap<String, std::collections::BTreeSet<u16>>) {
        if let Some(block) = &n.text {
            for p in block.paragraphs.iter().flatten().flat_map(|l| &l.pieces) {
                for w in p.text.split_whitespace() {
                    out.entry(w.to_string()).or_default().insert(fonts.faces[&p.face].weight);
                }
            }
        }
        n.children.iter().for_each(|c| walk(c, fonts, out));
    }
    c.pages.iter().map(|p| {
        let mut out = std::collections::BTreeMap::new();
        walk(&p.root, fonts, &mut out);
        out
    }).collect()
}

#[test]
fn a_slide_number_written_to_powerpoint_comes_back_as_the_slide_number() {
    let src = "slide\n  text \"x\"\nslide\n  text \"{slide_number} / {slide_count}\" size 30\n";
    let mut fonts = FontSet::new();
    let original = compile(src, &HashMap::<String, Vec<u8>>::new(), &mut fonts);
    let bytes = mango_tela::pptx::document(&original, &fonts, &mango_tela::pptx::Options::default()).expect("a package").bytes;
    let i = imported(&bytes);
    assert!(i.deck.contains("{slide_number} / 2"), "{}", i.deck);
}

#[test]
fn every_example_written_to_powerpoint_and_read_back_keeps_the_weights_of_its_words() {
    let files = example_files();
    let mut fonts = FontSet::new();
    for name in ["ortica-guide.tela", "ostrica-talk.tela", "ruta-seed.tela", "tempo-launch.tela"] {
        let src = String::from_utf8(files[name].clone()).expect("UTF-8");
        let original = compile(&src, &files, &mut fonts);
        let bytes = mango_tela::pptx::document(&original, &fonts, &mango_tela::pptx::Options::default()).expect("a package").bytes;
        let i = imported(&bytes);
        let back = compile(&i.deck, &i.media.iter().cloned().chain([("t-brand.tela".to_string(), i.brand.clone().into_bytes())]).collect::<HashMap<String, Vec<u8>>>(), &mut fonts);
        let (was, now) = (word_weights(&original, &fonts), word_weights(&back, &fonts));
        assert_eq!(was.len(), now.len(), "{name}: every slide comes back");
        for (n, (was, now)) in was.iter().zip(&now).enumerate() {
            for (word, weights) in was {
                assert_eq!(now.get(word), Some(weights), "{name}, slide {}: {word:?} is drawn in {weights:?}", n + 1);
            }
        }
    }
}
