//! The .pptx a deck is written to: a well-formed package for every example, and the shapes where the layout put them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::Path;

use mango_tela::fonts::FontSet;
use mango_tela::pptx::Options;

const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";

type Parts = BTreeMap<String, Vec<u8>>;

fn files(dir: &Path, base: &Path, out: &mut HashMap<String, Vec<u8>>) {
    for entry in std::fs::read_dir(dir).expect("the examples folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, base, out);
            continue;
        }
        let rel = path.strip_prefix(base).expect("inside the folder").to_string_lossy().replace('\\', "/");
        out.insert(rel, std::fs::read(&path).expect("a readable file"));
    }
}

fn unzip(bytes: &[u8]) -> Parts {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).expect("a part");
            let mut data = Vec::new();
            f.read_to_end(&mut data).expect("its bytes");
            (f.name().expect("a name").to_string(), data)
        })
        .collect()
}

fn export(src: &str, files: &HashMap<String, Vec<u8>>) -> Parts {
    let mut fonts = FontSet::new();
    let c = mango_tela::compile(src, files, &mut fonts);
    assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
    unzip(&mango_tela::pptx::document(&c, &fonts, &Options::default()).expect("a package").bytes)
}

fn xml(parts: &Parts, name: &str) -> String {
    String::from_utf8(parts.get(name).unwrap_or_else(|| panic!("no part {name}")).clone()).expect("UTF-8")
}

fn is_xml(name: &str) -> bool {
    name.ends_with(".xml") || name.ends_with(".rels")
}

/// The folder of a part, and the part a relationship's target names, from the part that holds the relationships.
fn target(rels_name: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.to_string();
    }
    let source = rels_name.replace("_rels/", "").trim_end_matches(".rels").to_string();
    let mut dir: Vec<&str> = source.split('/').collect();
    dir.pop();
    for seg in target.split('/') {
        match seg {
            ".." => _ = dir.pop(),
            "." => {}
            s => dir.push(s),
        }
    }
    dir.join("/")
}

fn rel_ids(parts: &Parts, rels_name: &str) -> HashMap<String, String> {
    let text = xml(parts, rels_name);
    let doc = roxmltree::Document::parse(&text).expect("relationships parse");
    doc.descendants().filter(|n| n.has_tag_name("Relationship")).map(|n| (n.attribute("Id").expect("an Id").to_string(), n.attribute("Target").expect("a Target").to_string())).collect()
}

/// Every part parses, has a content type, and every relationship and every id used in a slide resolves.
fn check_package(name: &str, parts: &Parts) {
    for (part, data) in parts {
        if is_xml(part) {
            roxmltree::Document::parse(std::str::from_utf8(data).unwrap_or_else(|_| panic!("{name}: {part} is not UTF-8"))).unwrap_or_else(|e| panic!("{name}: {part} does not parse: {e}"));
        }
    }
    let types = xml(parts, "[Content_Types].xml");
    let types = roxmltree::Document::parse(&types).expect("content types parse");
    let defaults: HashSet<&str> = types.descendants().filter(|n| n.has_tag_name("Default")).filter_map(|n| n.attribute("Extension")).collect();
    let overrides: HashSet<&str> = types.descendants().filter(|n| n.has_tag_name("Override")).filter_map(|n| n.attribute("PartName")).collect();
    for part in parts.keys().filter(|p| *p != "[Content_Types].xml") {
        let ext = part.rsplit('.').next().unwrap_or("");
        assert!(overrides.contains(format!("/{part}").as_str()) || defaults.contains(ext), "{name}: {part} has no content type");
    }
    for o in &overrides {
        assert!(parts.contains_key(&o[1..]), "{name}: a content type for {o}, which is not in the package");
    }
    for rels in parts.keys().filter(|p| p.ends_with(".rels")) {
        let text = xml(parts, rels);
        let doc = roxmltree::Document::parse(&text).expect("relationships parse");
        for rel in doc.descendants().filter(|n| n.has_tag_name("Relationship")) {
            if rel.attribute("TargetMode") == Some("External") {
                continue;
            }
            let to = target(rels, rel.attribute("Target").expect("a Target"));
            assert!(parts.contains_key(&to), "{name}: {rels} points to {to}, which is not in the package");
        }
    }
    let root = xml(parts, "_rels/.rels");
    assert!(root.contains("ppt/presentation.xml"), "{name}: the package starts at the presentation");
    let pres = xml(parts, "ppt/presentation.xml");
    let doc = roxmltree::Document::parse(&pres).expect("parses");
    let rels = rel_ids(parts, "ppt/_rels/presentation.xml.rels");
    let mut sld_ids = HashSet::new();
    for id in doc.descendants().filter(|n| n.has_tag_name((P, "sldId"))) {
        let rid = id.attribute((REL_NS, "id")).expect("a slide's r:id");
        assert!(rels.contains_key(rid), "{name}: slide {rid} is not related");
        assert!(sld_ids.insert(id.attribute("id").expect("an id").to_string()), "{name}: a slide id twice");
        assert!(id.attribute("id").and_then(|i| i.parse::<u32>().ok()).is_some_and(|i| i >= 256), "{name}: slide ids start at 256");
    }
    for id in doc.descendants().filter(|n| n.has_tag_name((P, "sldMasterId")) || n.has_tag_name((P, "notesMasterId"))) {
        assert!(rels.contains_key(id.attribute((REL_NS, "id")).expect("an r:id")), "{name}: a master is not related");
    }
    for slide in parts.keys().filter(|p| p.starts_with("ppt/slides/slide")) {
        let text = xml(parts, slide);
        let doc = roxmltree::Document::parse(&text).expect("parses");
        let mut ids = HashSet::new();
        for shape in doc.descendants().filter(|n| n.has_tag_name((P, "cNvPr"))) {
            assert!(ids.insert(shape.attribute("id").expect("an id").to_string()), "{name}: {slide}: shape id {:?} twice", shape.attribute("id"));
        }
        let slide_rels = rel_ids(parts, &slide.replace("slides/", "slides/_rels/").replace(".xml", ".xml.rels"));
        for n in doc.descendants() {
            for att in n.attributes().filter(|a| a.namespace() == Some(REL_NS)) {
                assert!(slide_rels.contains_key(att.value()), "{name}: {slide}: {} is not related", att.value());
            }
        }
    }
}

#[test]
fn every_example_makes_a_well_formed_package() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = HashMap::new();
    files(&root.join("examples"), &root.join("examples"), &mut all);
    let mut decks: Vec<&String> = all.keys().filter(|k| k.ends_with(".tela")).collect();
    decks.sort();
    let mut checked = 0;
    for deck in decks {
        let source = String::from_utf8(all[deck].clone()).expect("a deck is UTF-8");
        let mut fonts = FontSet::new();
        let c = mango_tela::compile(&source, &all, &mut fonts);
        if c.pages.is_empty() {
            continue;
        }
        let bytes = mango_tela::pptx::document(&c, &fonts, &Options::default()).unwrap_or_else(|e| panic!("{deck}: {e}")).bytes;
        let parts = unzip(&bytes);
        check_package(deck, &parts);
        let slides = parts.keys().filter(|p| p.starts_with("ppt/slides/slide") && p.ends_with(".xml")).count();
        assert_eq!(slides, c.pages.len(), "{deck}: a part for each slide");
        checked += 1;
    }
    assert!(checked >= 2, "the examples hold at least two decks");
}

fn attr<'a>(n: roxmltree::Node<'a, 'a>, name: &str) -> &'a str {
    n.attribute(name).unwrap_or_else(|| panic!("no {name} on {:?}", n.tag_name()))
}

fn child<'a>(n: roxmltree::Node<'a, 'a>, ns: &str, name: &str) -> roxmltree::Node<'a, 'a> {
    n.children().find(|c| c.has_tag_name((ns, name))).unwrap_or_else(|| panic!("no {name} in {:?}", n.tag_name()))
}

/// The shape on the slide whose name is `name`.
fn shape<'a>(doc: &'a roxmltree::Document, name: &str) -> roxmltree::Node<'a, 'a> {
    let named = doc.descendants().find(|n| n.has_tag_name((P, "cNvPr")) && n.attribute("name") == Some(name)).unwrap_or_else(|| panic!("no shape {name}"));
    named.parent().and_then(|p| p.parent()).expect("a shape")
}

#[test]
fn plain_shapes_land_where_the_layout_put_them() {
    let src = "deck accent #E8590C color #14161B fill #F6F4EF\nslide\n  rect at 100 50 w 200 h 100 fill #FF0000 stroke #0000FF 4\n  ellipse at 400 50 w 100 h 100 fill alpha(#00FF00, 0.5)\n  line at 100 300 w 400 stroke #000000 6\n";
    let parts = export(src, &HashMap::new());
    check_package("plain", &parts);
    let pres = xml(&parts, "ppt/presentation.xml");
    assert!(pres.contains(r#"<p:sldSz cx="12192000" cy="6858000"/>"#), "{pres}");

    let slide = xml(&parts, "ppt/slides/slide1.xml");
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let rect = shape(&doc, "tela:rect 3");
    let sp_pr = child(rect, P, "spPr");
    let xfrm = child(sp_pr, A, "xfrm");
    let (off, ext) = (child(xfrm, A, "off"), child(xfrm, A, "ext"));
    assert_eq!((attr(off, "x"), attr(off, "y"), attr(ext, "cx"), attr(ext, "cy")), ("635000", "317500", "1270000", "635000"));
    assert_eq!(attr(child(sp_pr, A, "prstGeom"), "prst"), "rect");
    assert_eq!(attr(child(child(sp_pr, A, "solidFill"), A, "srgbClr"), "val"), "FF0000");
    let ln = child(sp_pr, A, "ln");
    assert_eq!((attr(ln, "w"), attr(child(child(ln, A, "solidFill"), A, "srgbClr"), "val")), ("25400", "0000FF"));

    let ellipse = child(shape(&doc, "tela:ellipse 4"), P, "spPr");
    assert_eq!(attr(child(ellipse, A, "prstGeom"), "prst"), "ellipse");
    let colour = child(child(ellipse, A, "solidFill"), A, "srgbClr");
    assert_eq!((attr(colour, "val"), attr(child(colour, A, "alpha"), "val")), ("00FF00", "50196"));

    let line = shape(&doc, "tela:line 5");
    assert_eq!(line.tag_name().name(), "cxnSp", "a line is a connector");
    let sp_pr = child(line, P, "spPr");
    assert_eq!(attr(child(sp_pr, A, "prstGeom"), "prst"), "line");
    assert_eq!(attr(child(sp_pr, A, "ln"), "w"), "38100");

    let theme = xml(&parts, "ppt/theme/theme1.xml");
    let doc = roxmltree::Document::parse(&theme).expect("parses");
    let colour = |slot: &str| attr(child(child(doc.descendants().find(|n| n.has_tag_name((A, "clrScheme"))).expect("a scheme"), A, slot), A, "srgbClr"), "val").to_string();
    assert_eq!((colour("dk1").as_str(), colour("lt1").as_str(), colour("accent1").as_str()), ("14161B", "F6F4EF", "E8590C"), "the picker shows the brand");
    assert!(theme.contains(r#"<a:latin typeface="Inter""#), "the deck's font is the theme's");
}

#[test]
fn a_deck_is_one_slide_part_for_each_slide_in_order() {
    let parts = export("slide\n  rect w 10 h 10 fill #000000\nslide\n  ellipse w 10 h 10 fill #000000\nslide\n  line w 10\n", &HashMap::new());
    check_package("three", &parts);
    for (n, shape) in ["tela:rect 2", "tela:ellipse 4", "tela:line 6"].iter().enumerate() {
        let slide = xml(&parts, &format!("ppt/slides/slide{}.xml", n + 1));
        assert!(slide.contains(shape), "{slide}");
    }
}

fn slide_doc(parts: &Parts, n: usize) -> String {
    xml(parts, &format!("ppt/slides/slide{n}.xml"))
}

fn gs_positions(doc: &roxmltree::Document) -> Vec<String> {
    doc.descendants().filter(|n| n.has_tag_name((A, "gs"))).map(|n| attr(n, "pos").to_string()).collect()
}

#[test]
fn the_slide_fill_is_the_slide_background_and_not_a_shape() {
    let parts = export("deck fill #F6F4EF\nslide\n  rect w 10 h 10 fill #000000\nslide fill gradient(90, #000000, #FFFFFF)\n  rect w 10 h 10 fill #000000\n", &HashMap::new());
    check_package("bg", &parts);
    let one = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&one).expect("parses");
    let bg = doc.descendants().find(|n| n.has_tag_name((P, "bg"))).expect("a background");
    assert_eq!(attr(child(child(child(bg, P, "bgPr"), A, "solidFill"), A, "srgbClr"), "val"), "F6F4EF");
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name((P, "sp"))).count(), 1, "only the rect is a shape");
    let two = slide_doc(&parts, 2);
    let doc = roxmltree::Document::parse(&two).expect("parses");
    assert_eq!(gs_positions(&doc), ["0", "100000"]);
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name((P, "sp"))).count(), 1);
}

fn geometry(parts: &Parts, shape_name: &str) -> String {
    let slide = slide_doc(parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let sp_pr = child(shape(&doc, shape_name), P, "spPr");
    let geom = sp_pr.children().find(|n| n.has_tag_name((A, "prstGeom")) || n.has_tag_name((A, "custGeom"))).expect("a geometry");
    let adj: Vec<String> = geom.descendants().filter(|n| n.has_tag_name((A, "gd"))).map(|n| format!("{}={}", attr(n, "name"), attr(n, "fmla"))).collect();
    format!("{} {}", geom.attribute("prst").unwrap_or("custGeom"), adj.join(" ")).trim().to_string()
}

#[test]
fn rounded_corners_are_presets_when_they_can_be_and_an_outline_when_not() {
    let src = "slide\n  rect w 200 h 100 radius 25 fill #000000\n  rect w 200 h 100 radius 999 fill #000000\n  rect w 200 h 100 radius 40 40 0 0 fill #000000\n  rect w 200 h 100 radius 40 10 40 10 fill #000000\n  rect w 200 h 100 radius 40 0 0 0 fill #000000\n  rect w 200 h 100 fill #000000\n";
    let parts = export(src, &HashMap::new());
    check_package("round", &parts);
    assert_eq!(geometry(&parts, "tela:rect 2"), "roundRect adj=val 25000");
    assert_eq!(geometry(&parts, "tela:rect 3"), "roundRect adj=val 50000", "a corner is at most half the shorter side");
    assert_eq!(geometry(&parts, "tela:rect 4"), "round2SameRect adj1=val 40000 adj2=val 0");
    assert_eq!(geometry(&parts, "tela:rect 5"), "round2DiagRect adj1=val 40000 adj2=val 10000");
    assert_eq!(geometry(&parts, "tela:rect 6"), "custGeom");
    assert_eq!(geometry(&parts, "tela:rect 7"), "rect");
}

#[test]
fn a_path_is_an_outline_in_its_own_box() {
    let parts = export("slide\n  poly [[0, 0], [1, 1], [1, 0]] at 100 50 w 200 h 100 closed fill #FF0000\n  poly [[0, 1], [0.5, 0], [1, 1]] w 200 h 100 smooth stroke #000000 4\n  arc w 100 h 100 from 0 to 180 thick 20 fill #00FF00\n", &HashMap::new());
    check_package("path", &parts);
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let tri = child(shape(&doc, "tela:poly 2"), P, "spPr");
    let ext = child(child(tri, A, "xfrm"), A, "ext");
    let path = child(child(child(tri, A, "custGeom"), A, "pathLst"), A, "path");
    assert_eq!((attr(path, "w"), attr(path, "h")), (attr(ext, "cx"), attr(ext, "cy")), "the outline's units are EMU of the box");
    let verbs: Vec<&str> = path.children().filter(|n| n.is_element()).map(|n| n.tag_name().name()).collect();
    assert_eq!(verbs, ["moveTo", "lnTo", "lnTo", "close"]);
    let points: Vec<(String, String)> = path.descendants().filter(|n| n.has_tag_name((A, "pt"))).map(|n| (attr(n, "x").to_string(), attr(n, "y").to_string())).collect();
    assert_eq!(points[1], (String::from("1270000"), String::from("635000")), "(1, 1) is the box's far corner");
    let curve = shape(&doc, "tela:poly 3");
    assert!(curve.descendants().any(|n| n.has_tag_name((A, "cubicBezTo"))), "a smooth line is made of curves");
    let ring = shape(&doc, "tela:arc 4");
    let curves = ring.descendants().filter(|n| n.has_tag_name((A, "cubicBezTo"))).count();
    assert!(curves >= 2, "a ring of half a turn has curves on both edges: {curves}");
}

#[test]
fn strokes_are_round_and_dashes_are_in_widths() {
    let parts = export("slide\n  rect w 100 h 100 stroke #000000 2 dash 8 6\n  rect w 100 h 100 stroke #000000 4 dash 0 10 opacity 0.5\n", &HashMap::new());
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let ln = child(child(shape(&doc, "tela:rect 2"), P, "spPr"), A, "ln");
    assert_eq!((attr(ln, "w"), attr(ln, "cap")), ("12700", "rnd"));
    let ds = child(child(ln, A, "custDash"), A, "ds");
    assert_eq!((attr(ds, "d"), attr(ds, "sp")), ("400000", "300000"), "8 and 6 pixels of a 2 pixel line");
    assert!(ln.children().any(|n| n.has_tag_name((A, "round"))));
    let dots = child(child(shape(&doc, "tela:rect 3"), P, "spPr"), A, "ln");
    assert_eq!(attr(child(child(dots, A, "custDash"), A, "ds"), "d"), "0");
    assert_eq!(attr(child(child(child(dots, A, "solidFill"), A, "srgbClr"), A, "alpha"), "val"), "50000", "the element's opacity is in the colour");
}

#[test]
fn gradients_keep_where_tela_has_their_stops() {
    let parts = export(
        "slide\n  rect w 200 h 200 fill gradient(90, #000000, #808080, #FFFFFF)\n  rect w 200 h 200 fill gradient(180, #000000, #FFFFFF)\n  rect w 200 h 200 fill gradient(45, #FF0000, #0000FF)\n  rect w 200 h 100 fill radial(#FFFFFF, #000000)\n",
        &HashMap::new(),
    );
    check_package("gradients", &parts);
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let grad = |name: &str| {
        let sp = child(shape(&doc, name), P, "spPr");
        let g = child(sp, A, "gradFill");
        let stops: Vec<String> = child(g, A, "gsLst").children().filter(|n| n.is_element()).map(|n| attr(n, "pos").to_string()).collect();
        let lin = g.children().find(|n| n.has_tag_name((A, "lin"))).map(|n| (attr(n, "ang").to_string(), attr(n, "scaled").to_string()));
        (stops, lin)
    };
    assert_eq!(grad("tela:rect 2"), (vec!["0".into(), "50000".into(), "100000".into()], Some(("0".into(), "0".into()))), "to the right");
    assert_eq!(grad("tela:rect 3").1, Some(("5400000".into(), "0".into())), "down");
    let (stops, lin) = grad("tela:rect 4");
    assert_eq!(stops, ["0", "14645", "85355", "100000"], "at 45 degrees Tela's ends are inside the box: flat colour outside");
    assert_eq!(lin, Some(("18900000".into(), "0".into())));
    let (stops, lin) = grad("tela:rect 5");
    assert!(lin.is_none(), "a radial gradient has no angle");
    assert_eq!(stops, ["0", "70711", "100000"], "PowerPoint's circle ends at the corners: Tela's edge is 1 over the square root of two of the way");
    assert!(slide.contains(r#"<a:path path="circle">"#));
}

#[test]
fn a_shadow_is_one_effect_on_the_shape_not_sixteen_shapes() {
    let parts = export("slide\n  rect w 100 h 100 fill #FFFFFF shadow 20 8 #00000080\n  ellipse w 50 h 50 stroke #FF0000 3 shadow 12 0 #FF0000\n", &HashMap::new());
    check_package("shadow", &parts);
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name((P, "sp"))).count(), 2, "the rect and the ellipse");
    let shdw = child(child(child(shape(&doc, "tela:rect 2"), P, "spPr"), A, "effectLst"), A, "outerShdw");
    assert_eq!((attr(shdw, "blurRad"), attr(shdw, "dist"), attr(shdw, "dir"), attr(shdw, "rotWithShape")), ("190500", "50800", "5400000", "0"));
    let colour = child(shdw, A, "srgbClr");
    assert_eq!((attr(colour, "val"), attr(child(colour, A, "alpha"), "val")), ("000000", "50196"));
    let glow = child(child(child(shape(&doc, "tela:ellipse 3"), P, "spPr"), A, "effectLst"), A, "outerShdw");
    assert_eq!(attr(glow, "dist"), "0", "a glow has no offset");
}

#[test]
fn a_turned_element_is_a_group_turned_about_its_centre() {
    let parts = export("slide\n  stack at 100 100 w 200 h 100 rotate 30\n    rect fill #FF0000\n    ellipse w 50 h 50 fill #0000FF\n  rect w 10 h 10 fill #000000\n", &HashMap::new());
    check_package("rotate", &parts);
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let group = doc.descendants().find(|n| n.has_tag_name((P, "grpSp"))).expect("a group");
    let xfrm = child(child(group, P, "grpSpPr"), A, "xfrm");
    assert_eq!(attr(xfrm, "rot"), "1800000");
    let (off, ext, ch_off, ch_ext) = (child(xfrm, A, "off"), child(xfrm, A, "ext"), child(xfrm, A, "chOff"), child(xfrm, A, "chExt"));
    assert_eq!((attr(off, "x"), attr(off, "y"), attr(ext, "cx"), attr(ext, "cy")), ("635000", "635000", "1270000", "635000"));
    assert_eq!((attr(ch_off, "x"), attr(ch_off, "y"), attr(ch_ext, "cx"), attr(ch_ext, "cy")), ("635000", "635000", "1270000", "635000"), "children keep their page coordinates");
    assert_eq!(group.children().filter(|n| n.has_tag_name((P, "sp"))).count(), 2);
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name((P, "sp"))).count(), 3, "and the rect after it stays outside");
}

fn exported(src: &str, opts: &Options) -> (Parts, Vec<mango_tela::Diagnostic>) {
    let mut fonts = FontSet::new();
    let c = mango_tela::compile(src, &HashMap::<String, Vec<u8>>::new(), &mut fonts);
    assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
    let out = mango_tela::pptx::document(&c, &fonts, opts).expect("a package");
    (unzip(&out.bytes), out.warnings)
}

/// The text of a text body: a string for each paragraph, its lines joined by a newline.
fn paragraphs(body: roxmltree::Node) -> Vec<String> {
    body.children()
        .filter(|n| n.has_tag_name((A, "p")))
        .map(|p| {
            p.children()
                .filter_map(|n| match n.tag_name().name() {
                    "r" => Some(n.descendants().filter(|t| t.has_tag_name((A, "t"))).filter_map(|t| t.text()).collect::<String>()),
                    "br" => Some(String::from("\n")),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

/// The words the layout draws, and its list markers apart.
fn words(n: &mango_tela::layout::Node, text: &mut Vec<String>, markers: &mut Vec<String>) {
    use mango_tela::layout::Item;
    if let Some(block) = &n.text {
        let all = block.paragraphs.iter().flatten().flat_map(|l| &l.pieces).flat_map(|p| p.text.split_whitespace());
        text.extend(all.map(String::from));
    } else {
        for item in &n.items {
            if let Item::Text(t) = item {
                markers.push(t.text.trim_end().to_string());
            }
        }
    }
    n.children.iter().for_each(|c| words(c, text, markers));
}

#[test]
fn every_word_of_every_example_is_written_once() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = HashMap::new();
    files(&root.join("examples"), &root.join("examples"), &mut all);
    let mut decks: Vec<&String> = all.keys().filter(|k| k.ends_with(".tela")).collect();
    decks.sort();
    let mut counted = 0;
    for deck in decks {
        let source = String::from_utf8(all[deck].clone()).expect("a deck is UTF-8");
        let mut fonts = FontSet::new();
        let c = mango_tela::compile(&source, &all, &mut fonts);
        if c.pages.is_empty() {
            continue;
        }
        let parts = unzip(&mango_tela::pptx::document(&c, &fonts, &Options::default()).unwrap_or_else(|e| panic!("{deck}: {e}")).bytes);
        for (i, page) in c.pages.iter().enumerate() {
            let (mut want, mut markers) = (Vec::new(), Vec::new());
            words(&page.root, &mut want, &mut markers);
            let slide = slide_doc(&parts, i + 1);
            let doc = roxmltree::Document::parse(&slide).expect("parses");
            let got: Vec<String> = doc.descendants().filter(|n| n.has_tag_name((A, "t"))).filter_map(|t| t.text()).flat_map(|t| t.split_whitespace().map(String::from).collect::<Vec<_>>()).collect();
            // What is left once the layout's words are taken out can only be markers: where a list is shapes each is a
            // text, where it is a list it is a bullet and no text.
            let mut left = got;
            for w in &want {
                let at = left.iter().position(|g| g == w).unwrap_or_else(|| panic!("{deck}, slide {}: {w:?} is not written", i + 1));
                left.remove(at);
            }
            for l in &left {
                let at = markers.iter().position(|m| m == l).unwrap_or_else(|| panic!("{deck}, slide {}: {l:?} is written and is not in the layout", i + 1));
                markers.remove(at);
            }
            counted += want.len();
        }
    }
    assert!(counted > 500, "the examples hold many words: {counted}");
}

#[test]
fn a_text_frame_is_anchored_so_the_first_baseline_is_where_tela_has_it() {
    let src = "deck page 800 400\nslide\n  text \"One\\ntwo three\" size 40 w 300 padding 10 20 weight bold align center color #112233\n";
    let (parts, said) = exported(src, &Options::default());
    assert!(said.is_empty(), "{said:?}");
    check_package("text", &parts);
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let sp = shape(&doc, "tela:text 3");
    assert_eq!(attr(child(sp, P, "nvSpPr").children().find(|n| n.has_tag_name((P, "cNvSpPr"))).expect("cNvSpPr"), "txBox"), "1");
    let body = child(sp, P, "txBody");
    let props = child(body, A, "bodyPr");
    assert_eq!((attr(props, "wrap"), attr(props, "lIns"), attr(props, "rIns"), attr(props, "anchor")), ("none", "127000", "127000", "t"));
    assert!(props.children().any(|n| n.has_tag_name((A, "noAutofit"))));
    let mut fonts = FontSet::new();
    let c = mango_tela::compile(src, &HashMap::<String, String>::new(), &mut fonts);
    let node = &c.pages[0].root.children[0];
    let first = &node.text.as_ref().expect("a text").paragraphs[0][0];
    let want = first.baseline - node.bounds.1 - 0.75 * 50.0 - 0.01 * 40.0;
    let t_ins: f32 = attr(props, "tIns").parse().expect("a number");
    assert!((t_ins / 6350.0 - want).abs() < 0.01, "{t_ins} for {want} px");
    assert_eq!(paragraphs(body), ["One", "two three"]);
    let first_p = body.children().find(|n| n.has_tag_name((A, "p"))).expect("a paragraph");
    let ppr = child(first_p, A, "pPr");
    assert_eq!(attr(ppr, "algn"), "ctr");
    assert_eq!(attr(child(child(ppr, A, "lnSpc"), A, "spcPts"), "val"), "2500", "a line as tall as Tela made it: 50 px is 25 pt");
    let run = child(child(first_p, A, "r"), A, "rPr");
    assert_eq!((attr(run, "sz"), attr(run, "b")), ("2000", "1"), "40 px is 20 pt");
    assert_eq!(attr(child(child(run, A, "solidFill"), A, "srgbClr"), "val"), "112233");
    assert_eq!(attr(child(run, A, "latin"), "typeface"), "Inter");
}

#[test]
fn lines_break_where_tela_broke_them_unless_powerpoint_is_asked_to() {
    let src = "deck page 800 400\nslide\n  text \"alpha beta gamma delta\" size 40 w 250\n";
    let (parts, _) = exported(src, &Options::default());
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let breaks = doc.descendants().filter(|n| n.has_tag_name((A, "br"))).count();
    assert!(breaks >= 1);
    let body = child(shape(&doc, "tela:text 3"), P, "txBody");
    assert_eq!(attr(child(body, A, "bodyPr"), "wrap"), "none");
    assert_eq!(paragraphs(body)[0].replace('\n', " "), "alpha beta gamma delta");

    let (parts, _) = exported(src, &Options { reflow: true, ..Options::default() });
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name((A, "br"))).count(), 0, "no breaks of ours");
    let sp = shape(&doc, "tela:text 3");
    let body = child(sp, P, "txBody");
    assert_eq!(attr(child(body, A, "bodyPr"), "wrap"), "square");
    assert_eq!(paragraphs(body), ["alpha beta gamma delta"], "the lines run on");
    let ext = child(child(child(sp, P, "spPr"), A, "xfrm"), A, "ext");
    assert!(attr(ext, "cx").parse::<i64>().expect("a width") > 250 * 6350, "a little room more than Tela needed");
}

#[test]
fn faces_are_named_as_powerpoint_finds_them() {
    let src = "slide\n  text \"a\" font \"Inter\" weight 500\n  text \"b\" font \"Inter\" weight bold\n  text \"c\" font \"Archivo\" weight 500\n  text \"d\" font \"Fraunces\" italic\n  text \"e\" font \"Inter\" weight 900\n";
    let (parts, said) = exported(src, &Options::default());
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let face = |name: &str| {
        let run = child(child(child(child(shape(&doc, name), P, "txBody").children().find(|n| n.has_tag_name((A, "p"))).expect("a paragraph"), A, "r"), A, "rPr"), A, "latin");
        let rpr = run.parent().expect("rPr");
        (attr(run, "typeface").to_string(), rpr.attribute("b").is_some(), rpr.attribute("i").is_some())
    };
    assert_eq!(face("tela:text 2"), (String::from("Inter Medium"), false, false), "a weight in between has a name of its own");
    assert_eq!(face("tela:text 3"), (String::from("Inter"), true, false));
    assert_eq!(face("tela:text 4"), (String::from("Archivo Medium"), false, false));
    assert_eq!(face("tela:text 5"), (String::from("Fraunces"), false, true));
    assert_eq!(face("tela:text 6"), (String::from("Inter Black"), false, false));
    assert!(said.is_empty(), "every built-in weight has a name of its own: {said:?}");
}

#[test]
fn every_built_in_weight_is_written_by_the_name_its_font_is_installed_under() {
    let weights = [("Archivo", 600, "Archivo SemiBold"), ("Archivo", 900, "Archivo Black"), ("Inter", 800, "Inter ExtraBold"), ("Fraunces", 600, "Fraunces SemiBold"), ("Fraunces", 900, "Fraunces Black"), ("Fraunces", 300, "Fraunces Light"), ("Space Grotesk", 500, "Space Grotesk Medium")];
    let src: String = std::iter::once(String::from("slide\n")).chain(weights.iter().map(|(f, w, _)| format!("  text \"x\" font \"{f}\" weight {w}\n"))).collect();
    let (parts, said) = exported(&src, &Options::default());
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    for (i, (_, _, name)) in weights.iter().enumerate() {
        let latin = doc.descendants().filter(|n| n.has_tag_name((A, "latin"))).nth(i).expect("a run");
        assert_eq!(attr(latin, "typeface"), *name);
        assert!(latin.parent().expect("rPr").attribute("b").is_none(), "{name} is not the bold of its family");
    }
    assert!(said.is_empty(), "{said:?}");
}

#[test]
fn the_slide_number_is_powerpoints_field_and_the_count_is_text() {
    let src = "slide\n  text \"x\"\nslide\n  text \"{slide_number} / {slide_count}\" size 30\n";
    let (parts, said) = exported(src, &Options::default());
    assert!(said.is_empty(), "{said:?}");
    let slide = slide_doc(&parts, 2);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let fields: Vec<_> = doc.descendants().filter(|n| n.has_tag_name((A, "fld"))).collect();
    assert_eq!(fields.len(), 1, "{slide}");
    assert_eq!(attr(fields[0], "type"), "slidenum");
    assert!(!attr(fields[0], "id").is_empty(), "a field has an id");
    assert_eq!(child(fields[0], A, "t").text(), Some("2"), "the number it shows until PowerPoint counts again");
    assert!(fields[0].children().any(|n| n.has_tag_name((A, "rPr"))), "in the style of its text");
    let body = fields[0].ancestors().find(|n| n.has_tag_name((P, "txBody"))).expect("a text body");
    assert_eq!(paragraphs(body).concat(), " / 2", "the count stays text");
}

#[test]
fn underline_strike_and_spacing_are_text_properties_not_shapes() {
    let src = "slide\n  text \"Q3 \" size 40 tracking 0.1\n    span \"61%\" underline #FF0000\n    span \" up\" strike\n";
    let (parts, _) = exported(src, &Options::default());
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name((P, "sp"))).count(), 1, "the rules under and through the words are not shapes");
    let runs: Vec<_> = doc.descendants().filter(|n| n.has_tag_name((A, "rPr"))).collect();
    assert_eq!((runs[0].attribute("spc"), runs[0].attribute("u")), (Some("200"), None));
    assert_eq!((runs[1].attribute("u"), runs[1].attribute("strike")), (Some("sng"), None));
    assert_eq!(attr(child(child(child(runs[1], A, "uFill"), A, "solidFill"), A, "srgbClr"), "val"), "FF0000");
    assert_eq!((runs[2].attribute("strike"), runs[2].attribute("u")), (Some("sngStrike"), None));
}

#[test]
fn a_text_with_a_fill_is_one_shape() {
    let (parts, said) = exported("slide\n  text \"Hi\" fill #FF0000 radius 20 padding 10 shadow 10 stroke #000000 2\n  text \"Lost\" shadow 10\n", &Options::default());
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name((P, "sp"))).count(), 2);
    let sp = shape(&doc, "tela:text 2");
    let sp_pr = child(sp, P, "spPr");
    assert_eq!(attr(child(sp_pr, A, "prstGeom"), "prst"), "roundRect");
    assert_eq!(attr(child(child(sp_pr, A, "solidFill"), A, "srgbClr"), "val"), "FF0000");
    assert!(sp_pr.children().any(|n| n.has_tag_name((A, "effectLst"))));
    assert!(child(sp, P, "nvSpPr").children().find(|n| n.has_tag_name((P, "cNvSpPr"))).is_some_and(|n| n.attribute("txBox").is_none()), "a shape with words in it, not a text box");
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].line == 3 && said[0].message.contains("shadow"), "{said:?}");
}

fn picture_files() -> HashMap<String, Vec<u8>> {
    let mut webp = Vec::new();
    let pixels: Vec<u8> = (0..16).map(|i| if i % 4 == 3 { 255 } else { (i * 16) as u8 }).collect();
    image_webp::WebPEncoder::new(&mut webp).encode(&pixels, 2, 2, image_webp::ColorType::Rgba8).expect("a webp");
    HashMap::from([
        (String::from("wide.png"), include_bytes!("../src/testdata/wide.png").to_vec()),
        (String::from("tall.jpg"), include_bytes!("../src/testdata/tall.jpg").to_vec()),
        (String::from("small.webp"), webp),
    ])
}

#[test]
fn a_picture_is_a_picture_cropped_and_rounded_as_the_layout_drew_it() {
    let src = "slide\n  image \"wide.png\" w 100 h 100 radius 10 opacity 0.5 fill #FF0000 stroke #000000 2\n  image \"tall.jpg\" w 100 h 100 fit contain\n  image \"wide.png\" w 100 h 100\n";
    let parts = export(src, &picture_files());
    check_package("pictures", &parts);
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name((P, "pic"))).count(), 3);
    assert!(parts.keys().filter(|k| k.starts_with("ppt/media/")).count() == 2, "the same file used twice is stored once: {:?}", parts.keys().collect::<Vec<_>>());
    let rels = rel_ids(&parts, "ppt/slides/_rels/slide1.xml.rels");
    let pic = doc.descendants().find(|n| n.has_tag_name((P, "pic"))).expect("a picture");
    let blip = child(child(pic, P, "blipFill"), A, "blip");
    assert_eq!(rels[blip.attribute((REL_NS, "embed")).expect("an embed")], "../media/image1.png");
    assert_eq!(attr(child(blip, A, "alphaModFix"), "amt"), "50000");
    let crop = child(child(pic, P, "blipFill"), A, "srcRect");
    assert_eq!((crop.attribute("l"), crop.attribute("r"), crop.attribute("t"), crop.attribute("b")), (Some("25000"), Some("25000"), None, None), "a wide picture covering a square loses a quarter on each side");
    let sp_pr = child(pic, P, "spPr");
    assert_eq!(attr(child(sp_pr, A, "prstGeom"), "prst"), "roundRect");
    let ext = child(child(sp_pr, A, "xfrm"), A, "ext");
    assert_eq!((attr(ext, "cx"), attr(ext, "cy")), ("635000", "635000"));
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name((P, "sp"))).count(), 2, "its fill under it and its outline over it are shapes of their own");

    let contain = child(shape(&doc, "tela:image 3"), P, "spPr");
    let (off, ext) = (child(child(contain, A, "xfrm"), A, "off"), child(child(contain, A, "xfrm"), A, "ext"));
    assert_eq!((attr(off, "x"), attr(ext, "cx"), attr(ext, "cy")), ("158750", "317500", "635000"), "a tall picture contained in a square is half as wide, in the middle");
    assert!(child(shape(&doc, "tela:image 3"), P, "blipFill").children().all(|n| !n.has_tag_name((A, "srcRect")) || n.attributes().len() == 0), "nothing is cut");
}

#[test]
fn a_webp_picture_is_stored_as_png() {
    let parts = export("slide\n  image \"small.webp\" w 100 h 100\n", &picture_files());
    check_package("webp", &parts);
    let media: Vec<&String> = parts.keys().filter(|k| k.starts_with("ppt/media/")).collect();
    assert_eq!(media, ["ppt/media/image1.png"]);
    assert!(parts["ppt/media/image1.png"].starts_with(&[0x89, b'P', b'N', b'G']));
}

#[test]
fn what_the_speaker_says_goes_to_the_notes_of_the_slide() {
    let parts = export("slide\n  notes \"Open with the number.\"\n  notes \"Then {2} reasons & a <break>.\"\n  text \"40\"\nslide\n  text \"b\"\n", &HashMap::new());
    check_package("notes", &parts);
    let names: Vec<&String> = parts.keys().filter(|k| k.contains("notes")).collect();
    assert!(parts.contains_key("ppt/notesSlides/notesSlide1.xml") && !parts.contains_key("ppt/notesSlides/notesSlide2.xml"), "{names:?}");
    assert!(parts.contains_key("ppt/notesMasters/notesMaster1.xml") && parts.contains_key("ppt/theme/theme2.xml"));
    let notes = xml(&parts, "ppt/notesSlides/notesSlide1.xml");
    let doc = roxmltree::Document::parse(&notes).expect("parses");
    let body = doc.descendants().find(|n| n.has_tag_name((P, "txBody"))).expect("a text body");
    assert_eq!(paragraphs(body), ["Open with the number.", "Then 2 reasons & a <break>."]);
    let ph: Vec<&str> = doc.descendants().filter(|n| n.has_tag_name((P, "ph"))).filter_map(|n| n.attribute("type")).collect();
    assert_eq!(ph, ["sldImg", "body"]);
    let pres = xml(&parts, "ppt/presentation.xml");
    assert!(pres.find("notesMasterIdLst").expect("a notes master") < pres.find("sldIdLst").expect("slides"), "{pres}");
    let rels = xml(&parts, "ppt/slides/_rels/slide1.xml.rels");
    assert!(rels.contains("../notesSlides/notesSlide1.xml"), "{rels}");
    let plain = export("slide\n  text \"b\"\n", &HashMap::new());
    assert!(!plain.keys().any(|k| k.contains("notes")), "no notes, no notes parts");
    assert!(!xml(&plain, "ppt/presentation.xml").contains("notesMasterIdLst"));
}

fn layout_of(src: &str) -> mango_tela::Compiled {
    let mut fonts = FontSet::new();
    let c = mango_tela::compile(src, &HashMap::<String, String>::new(), &mut fonts);
    assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
    c
}

#[test]
fn a_list_is_one_text_box_of_bulleted_paragraphs_hung_where_the_layout_drew_them() {
    let src = "deck page 1000 600\nslide\n  list gap 20 12 size 30 marker number #FF0000\n    text \"Steel prices\" weight bold\n    list marker \"–\" size 24 color #333333\n      text \"Up 9%\"\n    text \"Rentals\"\n";
    let (parts, said) = exported(src, &Options::default());
    assert!(said.is_empty(), "{said:?}");
    check_package("list", &parts);
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name((P, "sp"))).count(), 1, "one shape for the whole list");
    let body = child(shape(&doc, "tela:list 3"), P, "txBody");
    assert_eq!(paragraphs(body), ["Steel prices", "Up 9%", "Rentals"]);
    let ppr: Vec<_> = body.children().filter(|n| n.has_tag_name((A, "p"))).map(|p| child(p, A, "pPr")).collect();
    assert_eq!(attr(child(ppr[0], A, "buAutoNum"), "type"), "arabicPeriod");
    assert_eq!(attr(child(child(ppr[0], A, "buClr"), A, "srgbClr"), "val"), "FF0000");
    assert_eq!((attr(ppr[0], "lvl"), attr(ppr[1], "lvl"), attr(ppr[2], "lvl")), ("0", "1", "0"));
    assert_eq!(attr(child(ppr[1], A, "buChar"), "char"), "–");
    assert_eq!(attr(child(child(ppr[1], A, "buClr"), A, "srgbClr"), "val"), "333333");

    let c = layout_of(src);
    let list = &c.pages[0].root.children[0];
    let items = [&list.children[0], &list.children[1].children[0], &list.children[2]];
    let baselines: Vec<f32> = items.iter().map(|n| n.text.as_ref().expect("a text").paragraphs[0][0].baseline).collect();
    for (i, item) in items.iter().enumerate() {
        let text_x = item.text.as_ref().expect("a text").inner.0;
        let marl: f32 = attr(ppr[i], "marL").parse().expect("a number");
        assert!((marl / 6350.0 - (text_x - list.bounds.0)).abs() < 0.01, "item {i}: {marl}");
        let indent: f32 = attr(ppr[i], "indent").parse().expect("a number");
        assert!(indent < 0.0, "the marker hangs to the left of the words: {indent}");
        if i > 0 {
            let space: f32 = attr(child(child(ppr[i], A, "spcBef"), A, "spcPts"), "val").parse().expect("a number");
            let line: f32 = attr(child(child(ppr[i], A, "lnSpc"), A, "spcPts"), "val").parse().expect("a number");
            assert!(((space + line) / 50.0 - (baselines[i] - baselines[i - 1])).abs() < 0.6, "the baselines are as far apart as in the layout: {space} {line}");
        }
    }
}

#[test]
fn a_list_with_a_fill_is_drawn_as_shapes_with_text_markers() {
    let parts = export("slide\n  list fill #EEEEEE size 30\n    text \"One\"\n    text \"Two\"\n", &HashMap::new());
    let slide = slide_doc(&parts, 1);
    assert!(!slide.contains("buChar") && slide.contains("<a:t>•</a:t>"), "{slide}");
}

#[test]
fn a_table_is_a_table_with_the_rules_between_rows_as_borders() {
    let src = "deck page 1000 600\nslide\n  table [1, 2] w 600\n    row color #6B6F78 fill #EEEEEE\n      text \"Model\" padding 10 20\n      text \"Bikes\" padding 10 20 align right\n    line stroke #14161B 2\n    row\n      text \"City\" padding 10 20\n      text \"1,240\" padding 10 20 align right\n";
    let (parts, said) = exported(src, &Options::default());
    assert!(said.is_empty(), "{said:?}");
    check_package("table", &parts);
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let frame = doc.descendants().find(|n| n.has_tag_name((P, "graphicFrame"))).expect("a table");
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name((P, "sp"))).count(), 0, "no shapes besides it");
    let cols: Vec<&str> = frame.descendants().filter(|n| n.has_tag_name((A, "gridCol"))).map(|n| attr(n, "w")).collect();
    assert_eq!(cols, ["1270000", "2540000"]);
    let rows: Vec<_> = frame.descendants().filter(|n| n.has_tag_name((A, "tr"))).collect();
    assert_eq!(rows.len(), 2);
    fn cells<'a>(row: roxmltree::Node<'a, 'a>) -> Vec<roxmltree::Node<'a, 'a>> {
        row.children().filter(|n| n.has_tag_name((A, "tc"))).collect()
    }
    let texts: Vec<Vec<String>> = rows.iter().map(|r| cells(*r).iter().map(|c| paragraphs(child(*c, A, "txBody")).join("")).collect()).collect();
    assert_eq!(texts, [["Model", "Bikes"], ["City", "1,240"]]);
    let pr = |row: usize, col: usize| child(cells(rows[row])[col], A, "tcPr");
    assert_eq!(attr(child(child(pr(0, 0), A, "solidFill"), A, "srgbClr"), "val"), "EEEEEE", "the row's fill is the cells'");
    assert!(pr(1, 0).children().any(|n| n.has_tag_name((A, "noFill"))));
    for (row, side) in [(0, "lnB"), (1, "lnT")] {
        let border = child(pr(row, 1), A, side);
        assert_eq!(attr(border, "w"), "12700", "the rule is the border between the rows");
        assert_eq!(attr(child(child(border, A, "solidFill"), A, "srgbClr"), "val"), "14161B");
    }
    assert_eq!(attr(child(pr(0, 0), A, "lnT"), "w"), "0");
    assert_eq!(attr(pr(0, 0), "marL"), "127000", "a cell's padding is its margin");
    let algn = |row: usize, col: usize| attr(child(child(cells(rows[row])[col], A, "txBody").children().find(|n| n.has_tag_name((A, "p"))).expect("a paragraph"), A, "pPr"), "algn").to_string();
    assert_eq!((algn(0, 0), algn(0, 1)), (String::from("l"), String::from("r")));

    let c = layout_of(src);
    let table = &c.pages[0].root.children[0];
    let first = table.children[0].children[0].text.as_ref().expect("a text").paragraphs[0][0].clone();
    let want = first.baseline - table.bounds.1 - 0.75 * first.height - 0.01 * first.pieces[0].size;
    let mar_t: f32 = attr(pr(0, 0), "marT").parse().expect("a number");
    assert!((mar_t / 6350.0 - want).abs() < 0.01, "the first baseline is where the layout has it: {mar_t} for {want}");
    let heights: i64 = rows.iter().map(|r| attr(*r, "h").parse::<i64>().expect("a number")).sum();
    assert_eq!(heights, (table.bounds.3 * 6350.0).round() as i64, "the rows add up to the table");
}

#[test]
fn a_table_that_is_not_all_text_or_is_turned_is_drawn_as_shapes() {
    for src in [
        "slide\n  table [1, 1]\n    row\n      rect w 10 h 10 fill #000000\n      text \"b\"\n",
        "slide\n  stack rotate 10\n    table [1, 1]\n      row\n        text \"a\"\n        text \"b\"\n",
        "slide\n  table [1, 1] fill #EEEEEE\n    row\n      text \"a\"\n      text \"b\"\n",
    ] {
        let parts = export(src, &HashMap::new());
        check_package("not a table", &parts);
        assert!(!slide_doc(&parts, 1).contains("graphicFrame"), "{src}");
    }
}

fn strict() -> Options {
    Options { strict: true, ..Options::default() }
}

fn exported_files(src: &str, files: &HashMap<String, Vec<u8>>, opts: &Options) -> Result<(Parts, Vec<mango_tela::Diagnostic>), String> {
    let mut fonts = FontSet::new();
    let c = mango_tela::compile(src, files, &mut fonts);
    assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics);
    let out = mango_tela::pptx::document(&c, &fonts, opts)?;
    Ok((unzip(&out.bytes), out.warnings))
}

#[test]
fn a_clip_cuts_a_picture_that_stands_out_of_it_to_its_box_and_corners() {
    let src = "slide\n  stack at 100 100 w 200 h 100 clip radius 20\n    image \"wide.png\" w 400 h 100 place left\n";
    let (parts, said) = exported_files(src, &picture_files(), &Options::default()).expect("a package");
    assert!(said.is_empty(), "{said:?}");
    check_package("clip picture", &parts);
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let pic = doc.descendants().find(|n| n.has_tag_name((P, "pic"))).expect("a picture");
    let sp_pr = child(pic, P, "spPr");
    let ext = child(child(sp_pr, A, "xfrm"), A, "ext");
    assert_eq!((attr(ext, "cx"), attr(ext, "cy")), ("1270000", "635000"), "as large as the clip");
    assert_eq!(geometry_of(sp_pr), "roundRect adj=val 20000", "with the clip's corners");
    let crop = child(child(pic, P, "blipFill"), A, "srcRect");
    assert!(crop.attribute("r").is_some_and(|r| r.parse::<i64>().expect("a number") > 0), "what stands out is cropped away");
}

fn geometry_of(sp_pr: roxmltree::Node) -> String {
    let geom = sp_pr.children().find(|n| n.has_tag_name((A, "prstGeom")) || n.has_tag_name((A, "custGeom"))).expect("a geometry");
    let adj: Vec<String> = geom.descendants().filter(|n| n.has_tag_name((A, "gd"))).map(|n| format!("{}={}", attr(n, "name"), attr(n, "fmla"))).collect();
    format!("{} {}", geom.attribute("prst").unwrap_or("custGeom"), adj.join(" ")).trim().to_string()
}

#[test]
fn a_clip_cuts_a_flat_rectangle_that_stands_out_of_it() {
    let src = "slide\n  stack at 100 100 w 200 h 100 clip radius 30\n    rect w 300 h 100 fill #FF0000 place left\n";
    let (parts, said) = exported_files(src, &HashMap::new(), &Options::default()).expect("a package");
    assert!(said.is_empty(), "{said:?}");
    let slide = slide_doc(&parts, 1);
    let doc = roxmltree::Document::parse(&slide).expect("parses");
    let sp_pr = child(shape(&doc, "tela:rect 3"), P, "spPr");
    let ext = child(child(sp_pr, A, "xfrm"), A, "ext");
    assert_eq!(attr(ext, "cx"), "1270000");
    assert_eq!(geometry_of(sp_pr), "roundRect adj=val 30000");
}

#[test]
fn what_is_inside_its_clip_is_written_as_if_there_were_none() {
    let src = "slide\n  stack at 100 100 w 200 h 100 clip radius 20\n    rect w 100 h 50 fill #FF0000 place center\n    ellipse w 40 h 40 fill #0000FF place center\n    text \"in\" color #FFFFFF place center\n";
    let (parts, said) = exported_files(src, &HashMap::new(), &strict()).expect("a package even when strict");
    assert!(said.is_empty(), "{said:?}");
    let slide = slide_doc(&parts, 1);
    assert!(slide.contains(r#"prst="rect""#) && slide.contains(r#"prst="ellipse""#) && slide.contains("<a:t>in</a:t>"));
}

#[test]
fn text_that_stands_out_of_a_clip_is_written_whole_and_said_or_refused_when_strict() {
    let src = "slide\n  stack at 100 100 w 100 h 50 clip\n    text \"spills\" size 40 at 60 0\n";
    let (parts, said) = exported_files(src, &HashMap::new(), &Options::default()).expect("a package");
    assert!(slide_doc(&parts, 1).contains("spills"));
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].line == 2 && said[0].message.contains("text"), "{said:?}");
    let refused = exported_files(src, &HashMap::new(), &strict()).expect_err("refused");
    assert!(refused.starts_with("2: "), "{refused}");
}

#[test]
fn shapes_that_stand_out_of_a_clip_are_written_as_a_picture_of_it() {
    let src = "slide\n  stack at 100 100 w 100 h 100 clip radius 20\n    ellipse at 60 0 w 100 h 100 fill #FF0000\n";
    let (parts, said) = exported_files(src, &HashMap::new(), &Options::default()).expect("a package");
    check_package("clip raster", &parts);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].line == 2 && said[0].message.contains("picture"), "{said:?}");
    let slide = slide_doc(&parts, 1);
    assert!(slide.contains("<p:pic>") && !slide.contains(r#"prst="ellipse""#), "{slide}");
    let media: Vec<&String> = parts.keys().filter(|k| k.starts_with("ppt/media/")).collect();
    assert_eq!(media.len(), 1);
    assert!(parts[media[0]].starts_with(&[0x89, b'P', b'N', b'G']));
    assert!(exported_files(src, &HashMap::new(), &strict()).is_err());
}

/// The font file inside a `.fntdata` part: an Embedded OpenType wrapper, uncompressed and unencrypted, read field by
/// field as PowerPoint reads it, so that the names and the font data start where the header says.
fn font_in_fntdata(data: &[u8], typeface: &str) -> Vec<u8> {
    let le16 = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]) as usize;
    let le32 = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().expect("four bytes")) as usize;
    assert_eq!(le32(0), data.len(), "the size the header gives is the part's");
    assert_eq!(le32(8), 0x0002_0002, "version 2.2");
    assert_eq!(le32(12), 0, "no compression, no encryption, no subset flag");
    assert_eq!(le16(34), 0x504C, "the magic number");
    let mut at = 80;
    let mut names = Vec::new();
    for _ in ["family", "style", "version", "full"] {
        assert_eq!(le16(at), 0, "the padding before a name");
        let size = le16(at + 2);
        let units: Vec<u16> = data[at + 4..at + 4 + size].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        names.push(String::from_utf16(&units).expect("UTF-16"));
        at += 4 + size;
    }
    assert_eq!(names[0].trim_end_matches('\0'), typeface, "the family name, the first of the names: {names:?}");
    assert_eq!((le16(at), le16(at + 2)), (0, 0), "the padding and an empty root string");
    at += 4 + 4 + 4 + 2;
    let signature = le16(at);
    at += 2 + signature + 4;
    let private = le32(at);
    at += 4 + private;
    assert_eq!(at, data.len() - le32(4), "the font data starts where the header ends");
    data[at..].to_vec()
}

/// The embedded fonts of a package: the typeface, then the slot (`regular`, `bold`, `italic`, `boldItalic`) and the font file in it.
fn embedded_fonts(parts: &Parts) -> Vec<(String, Vec<(String, Vec<u8>)>)> {
    let pres = xml(parts, "ppt/presentation.xml");
    let doc = roxmltree::Document::parse(&pres).expect("parses");
    let rels = rel_ids(parts, "ppt/_rels/presentation.xml.rels");
    doc.descendants()
        .filter(|n| n.has_tag_name((P, "embeddedFont")))
        .map(|f| {
            let typeface = attr(child(f, P, "font"), "typeface").to_string();
            let slots = f
                .children()
                .filter(|s| s.is_element() && !s.has_tag_name((P, "font")))
                .map(|s| {
                    let to = target("ppt/_rels/presentation.xml.rels", &rels[s.attribute((REL_NS, "id")).expect("an r:id")]);
                    (s.tag_name().name().to_string(), font_in_fntdata(&parts[&to], &typeface))
                })
                .collect();
            (typeface, slots)
        })
        .collect()
}

fn built_in(file: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts").join(file)).expect("a built-in font")
}

#[test]
fn the_faces_a_deck_uses_are_embedded_and_only_those() {
    let src = "slide\n  text \"a\" font \"Archivo\"\n  text \"b\" font \"Archivo\" weight bold\n  text \"c\" font \"Inter\" weight 500\n  text \"d\" font \"Fraunces\" italic\n";
    let (parts, said) = exported(src, &Options::default());
    check_package("embedded fonts", &parts);
    assert!(said.is_empty(), "{said:?}");
    let pres = xml(&parts, "ppt/presentation.xml");
    let doc = roxmltree::Document::parse(&pres).expect("parses");
    assert_eq!(doc.root_element().attribute("embedTrueTypeFonts"), Some("1"));
    assert_eq!(doc.root_element().attribute("saveSubsetFonts"), None, "whole fonts, so the text can be edited");
    let kinds: Vec<&str> = doc.root_element().children().filter(|n| n.is_element()).map(|n| n.tag_name().name()).collect();
    let at = |name: &str| kinds.iter().position(|k| *k == name).unwrap_or_else(|| panic!("no {name}"));
    assert!(at("notesSz") < at("embeddedFontLst"), "after the slide sizes, as the schema orders them: {kinds:?}");
    let fonts = embedded_fonts(&parts);
    let listed: Vec<(&str, Vec<&str>)> = fonts.iter().map(|(t, s)| (t.as_str(), s.iter().map(|(k, _)| k.as_str()).collect())).collect();
    assert_eq!(listed, [("Archivo", vec!["regular", "bold"]), ("Fraunces", vec!["italic"]), ("Inter Medium", vec!["regular"])]);
    assert_eq!(fonts[0].1[0].1, built_in("Archivo-Regular.ttf"), "the part gives back the font file");
    assert_eq!(fonts[0].1[1].1, built_in("Archivo-Bold.ttf"));
    assert_eq!(fonts[1].1[0].1, built_in("Fraunces-Italic.ttf"));
    assert_eq!(fonts[2].1[0].1, built_in("Inter-Medium.ttf"));
    let types = xml(&parts, "[Content_Types].xml");
    assert!(types.contains(r#"<Default Extension="fntdata" ContentType="application/x-fontdata"/>"#), "{types}");
    let rels = xml(&parts, "ppt/_rels/presentation.xml.rels");
    assert_eq!(rels.matches("relationships/font\"").count(), 4, "{rels}");
    assert_eq!(parts.keys().filter(|k| k.starts_with("ppt/fonts/")).count(), 4);
}

#[test]
fn a_deck_without_text_embeds_nothing() {
    let (parts, _) = exported("slide\n  rect at 10 10 w 50 h 50 fill #FF0000\n", &Options::default());
    let pres = xml(&parts, "ppt/presentation.xml");
    assert!(!pres.contains("embeddedFont") && !pres.contains("embedTrueTypeFonts"), "{pres}");
    assert!(parts.keys().all(|k| !k.starts_with("ppt/fonts/")));
}

#[test]
fn a_face_used_twice_is_embedded_once() {
    let src = "slide\n  text \"a\" font \"Archivo\"\n  text \"b\" font \"Archivo\"\nslide\n  text \"c\" font \"Archivo\"\n";
    let (parts, _) = exported(src, &Options::default());
    assert_eq!(parts.keys().filter(|k| k.starts_with("ppt/fonts/")).count(), 1);
}

#[test]
fn a_font_the_deck_brings_is_embedded() {
    let bytes = include_bytes!("../src/testdata/tela-test.ttf").to_vec();
    let files = HashMap::from([(String::from("brand/Test.ttf"), bytes.clone())]);
    let src = "use \"brand/Test.ttf\"\nslide\n  text \"a\" font \"Tela Test\"\n";
    let (parts, said) = exported_files(src, &files, &Options::default()).expect("a package");
    check_package("brought font", &parts);
    assert!(said.is_empty(), "{said:?}");
    let fonts = embedded_fonts(&parts);
    assert_eq!(fonts.len(), 1);
    assert_eq!(fonts[0].0, "Tela Test");
    assert_eq!(fonts[0].1, [(String::from("regular"), bytes)]);
}

#[test]
fn a_font_whose_licence_forbids_embedding_is_not_embedded_and_the_deck_says_so() {
    let mut bytes = include_bytes!("../src/testdata/tela-test.ttf").to_vec();
    let tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    let os2 = (0..tables).map(|i| 12 + 16 * i).find(|at| &bytes[*at..*at + 4] == b"OS/2").expect("an OS/2 table");
    let offset = u32::from_be_bytes(bytes[os2 + 8..os2 + 12].try_into().expect("four bytes")) as usize;
    bytes[offset + 8..offset + 10].copy_from_slice(&2u16.to_be_bytes());
    let files = HashMap::from([(String::from("brand/Test.ttf"), bytes)]);
    let src = "use \"brand/Test.ttf\"\nslide\n  text \"a\" font \"Tela Test\"\n";
    let (parts, said) = exported_files(src, &files, &Options::default()).expect("a package");
    check_package("restricted font", &parts);
    assert!(embedded_fonts(&parts).is_empty());
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].message.contains("Tela Test") && said[0].message.contains("not embedded"), "{said:?}");
}
