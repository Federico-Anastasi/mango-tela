use super::*;
use std::collections::HashMap;

fn pages_with(src: &str, files: &[(&str, &str)]) -> (Vec<Page>, Vec<Diagnostic>) {
    let mut fonts = FontSet::new();
    let files: HashMap<String, String> = files.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let c = crate::compile(src, &files, &mut fonts);
    (c.pages, c.diagnostics)
}

fn pages(src: &str) -> (Vec<Page>, Vec<Diagnostic>) {
    pages_with(src, &[])
}

/// Every shape of a page, in drawing order.
fn items(p: &Page) -> Vec<Item> {
    fn walk(n: &Node, out: &mut Vec<Item>) {
        out.extend(n.items.iter().cloned());
        n.children.iter().for_each(|c| walk(c, out));
    }
    let mut out = Vec::new();
    walk(&p.root, &mut out);
    out
}

fn rects(p: &Page) -> Vec<(f32, f32, f32, f32)> {
    items(p)
        .iter()
        .filter_map(|i| match i {
            Item::Rect { x, y, w, h, .. } => Some((*x, *y, *w, *h)),
            _ => None,
        })
        .collect()
}

fn origin(n: &Node) -> Vec<(&str, usize)> {
    n.origin.iter().map(|o| (&*o.file, o.line)).collect()
}

#[test]
fn a_page_is_a_tree_of_its_elements_and_each_knows_where_it_was_written() {
    let lib = "def card(t)
  column fill #FFFFFF
    text t
    content
";
    let (p, d) = pages_with("use \"lib.tela\"
slide
  card \"x\"
    text \"body\"
  rect w 10 h 10 fill #000000
", &[("lib.tela", lib)]);
    assert!(d.is_empty(), "{d:?}");
    let root = &p[0].root;
    assert_eq!((root.kind, origin(root)), ("slide", vec![("", 2)]));
    let card = &root.children[0];
    assert_eq!((card.kind, origin(card)), ("column", vec![("", 3), ("lib.tela", 2)]));
    assert!(matches!(card.items.as_slice(), [Item::Rect { .. }]), "{:?}", card.items);
    assert_eq!(origin(&card.children[0]), [("", 3), ("lib.tela", 3)]);
    assert_eq!(origin(&card.children[1]), [("", 4)], "the lines under a call are the caller's");
    assert_eq!((root.children[1].bounds.2, origin(&root.children[1])), (10.0, vec![("", 5)]));
}

#[test]
fn a_problem_inside_a_library_is_reported_on_the_deck_line_that_calls_it() {
    let lib = "def dot()
  rect w 10 h 10
def bad()
  text missing
";
    let (_, d) = pages_with("use \"lib.tela\"
slide
  dot
slide
  bad
", &[("lib.tela", lib)]);
    assert_eq!(d.iter().map(|x| (x.line, x.warning)).collect::<Vec<_>>(), [(3, true), (5, false)], "{d:?}");
    assert!(d[0].message.starts_with("in \"lib.tela\", line 2: a rect"), "{}", d[0].message);
    assert!(d[1].message.starts_with("in \"lib.tela\", line 4: `missing`"), "{}", d[1].message);
}

#[test]
fn a_row_splits_its_width_by_grow() {
    let (p, d) = pages("deck page 1000 500\nslide padding 100\n  row grow 1 gap 0\n    rect grow 2 fill #f00\n    rect grow 1 fill #0f0\n");
    assert!(d.is_empty(), "{d:?}");
    let r = rects(&p[0]);
    assert_eq!(r[1], (100.0, 100.0, 533.0, 300.0));
    assert_eq!(r[2], (633.0, 100.0, 267.0, 300.0));
}

#[test]
fn long_text_wraps_and_grows_taller() {
    let (p, d) = pages("deck page 1000 1000\nslide padding 100\n  column w 300\n    text \"one two three four five six seven eight nine ten\" size 40\n");
    assert!(d.is_empty(), "{d:?}");
    let baselines: Vec<f32> = items(&p[0]).iter().filter_map(|i| if let Item::Text(t) = i { Some(t.baseline) } else { None }).collect();
    let mut lines = baselines.clone();
    lines.dedup();
    assert!(lines.len() >= 3, "{lines:?}");
}

#[test]
fn a_squeezed_word_is_not_broken() {
    let (p, d) = pages("deck page 400 300\nslide\n  row w 200\n    text \"Solar\" size 40\n    rect grow 1 h 10 fill #000\n");
    assert!(d.is_empty(), "{d:?}");
    let runs = items(&p[0]).iter().filter(|i| matches!(i, Item::Text(_))).count();
    assert_eq!(runs, 1, "one word, one line");
}

#[test]
fn a_text_sits_inside_its_padding() {
    let (p, d) = pages("deck page 400 300
slide
  text \"Hi\" padding 50 0 0 30
");
    assert!(d.is_empty(), "{d:?}");
    let all = items(&p[0]);
    let Some(Item::Text(t)) = all.iter().find(|i| matches!(i, Item::Text(_))) else { panic!() };
    assert!(t.x >= 30.0 && t.baseline > 50.0, "{t:?}");
}

#[test]
fn a_text_taller_than_its_stack_runs_over_the_edge_the_stack_aligns_it_to() {
    let at = |valign: &str| {
        let (p, _) = pages(&format!("deck page 400 300
slide padding 100 0
  stack w 300 h 40 valign {valign}
    text \"Hi\" size 80
"));
        let all = items(&p[0]);
        let Some(Item::Text(t)) = all.iter().find(|i| matches!(i, Item::Text(_))) else { panic!() };
        t.baseline
    };
    // The line is about 96 px tall in a box 40 px tall that starts at 100: from the bottom it rises, from the top it falls.
    assert!(at("bottom") < at("top") - 40.0, "{} {}", at("bottom"), at("top"));
}

#[test]
fn spans_become_separate_runs_with_their_colours() {
    let (p, _) = pages("deck accent #FF0000\nslide\n  text \"plain *accent*\"\n");
    let all = items(&p[0]);
    let runs: Vec<&TextRun> = all.iter().filter_map(|i| if let Item::Text(t) = i { Some(t) } else { None }).collect();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1].color, [255, 0, 0, 255]);
    assert!(runs[1].x > runs[0].x);
}

#[test]
fn overflow_and_edges_are_reported() {
    let (_, d) = pages("deck page 400 300\nslide\n  column h 50\n    text \"a b c d e f g h i j k l m n o p q r s t u v w x y z\" size 60 h 50\n  text \"past the edge\" at 350 0\n  rect at 350 100 w 100 h 10 fill #000\n");
    assert_eq!(d.iter().filter(|x| x.message.contains("edge")).count(), 1, "a shape may bleed off the slide: {d:?}");
    assert!(d.iter().any(|x| x.warning && x.message.contains("spills")), "{d:?}");
    assert!(d.iter().any(|x| x.warning && x.message.contains("edge")), "{d:?}");
}

#[test]
fn a_plot_puts_elements_on_their_data_points_and_measures_them_on_itself() {
    let (p, d) = pages("deck page 1000 1000
slide padding 100
  plot w 800 h 400 xrange 0 10 yrange 0 100
    rect at 5 50 w 4 h 100% fill #f00
    rect at 10 100 w 20 h 20 place bottom_left fill #00f
");
    assert!(d.is_empty(), "{d:?}");
    let r = rects(&p[0]);
    assert_eq!(r[1], (498.0, 100.0, 4.0, 400.0), "a full-height marker at x = 5");
    assert_eq!(r[2], (880.0, 100.0, 20.0, 20.0), "below and left of the top right corner");
}

#[test]
fn two_corners_in_a_plot_make_a_box_in_data_units() {
    let (p, d) = pages("deck page 1000 1000
slide padding 100
  plot w 800 h 400 xrange 0 4 yrange 0 100
    rect at 1 0 1 50 w 40 fill #f00
    rect at 2 40 3 20 fill #00f
");
    assert!(d.is_empty(), "{d:?}");
    let r = rects(&p[0]);
    assert_eq!(r[1], (280.0, 300.0, 40.0, 200.0), "a bar: its own width, centred on x = 1, from 0 up to 50");
    assert_eq!(r[2], (500.0, 340.0, 200.0, 80.0), "a box between two data points, whichever corner comes first");
    let (_, d) = pages("slide\n  stack\n    rect at 0 0 10 10 fill #000\n");
    assert!(d.len() == 1 && d[0].message.contains("plot"), "{d:?}");
    let (_, d) = pages("slide\n  plot w 100 h 100\n    rect at 0 0 1 fill #000\n");
    assert!(d.len() == 1 && d[0].message.contains("two corners"), "{d:?}");
}

#[test]
fn a_plot_measures_its_data_inside_its_padding() {
    let (p, d) = pages("deck page 1000 1000
slide
  plot w 900 h 500 xrange 0 10 yrange 0 10 padding 0 0 100 100
    rect at 0 0 w 10 h 10 fill #f00
    rect at 5 10 5 0 w 10 fill #00f
");
    assert!(d.is_empty(), "{d:?}");
    let r = rects(&p[0]);
    assert_eq!(r[1], (95.0, 395.0, 10.0, 10.0), "0, 0 is the bottom left corner inside the padding");
    assert_eq!(r[2], (495.0, 0.0, 10.0, 400.0));
}

#[test]
fn underline_follows_the_words_it_is_written_on() {
    let (p, d) = pages("deck page 1000 400
slide color #111111
  text \"Rose \" size 50
    span \"61%\" underline
    span \" and \"
    span \"$482M\" underline #FF0000
  text \"All of it\" size 50 underline
    span \" but this\" underline none
");
    assert!(d.is_empty(), "{d:?}");
    let first = &p[0].root.children[0];
    let runs: Vec<&TextRun> = first.items.iter().filter_map(|i| if let Item::Text(t) = i { Some(t) } else { None }).collect();
    let lines: Vec<(f32, f32, f32, f32, Option<Paint>)> = first.items.iter().filter_map(|i| if let Item::Rect { x, y, w, h, fill, .. } = i { Some((*x, *y, *w, *h, fill.clone())) } else { None }).collect();
    assert_eq!(lines.len(), 2, "{:?}", first.items);
    let pct = runs.iter().find(|r| r.text == "61%").expect("a run for 61%");
    let end = pct.glyphs.last().map(|g| g.x + g.advance).unwrap();
    assert!((lines[0].0 - pct.x).abs() < 0.5 && (lines[0].0 + lines[0].2 - end).abs() < 0.5, "under 61% only: {lines:?} {pct:?}");
    assert!(lines[0].1 > pct.baseline && lines[0].1 < pct.baseline + 10.0 && lines[0].3 > 1.0 && lines[0].3 < 6.0, "just below the baseline, thin: {lines:?}");
    assert_eq!((lines[0].4.clone(), lines[1].4.clone()), (Some(Paint::Solid([17, 17, 17, 255])), Some(Paint::Solid([255, 0, 0, 255]))));
    let second = &p[0].root.children[1];
    let lines = second.items.iter().filter(|i| matches!(i, Item::Rect { .. })).count();
    assert_eq!(lines, 1, "a span can take it off: {:?}", second.items);
}

#[test]
fn a_word_wider_than_its_box_is_reported() {
    let (_, d) = pages("deck page 800 400
slide align left
  row w 100
    text \"Supercalifragilistic\" size 40
");
    assert!(d.len() == 1 && d[0].warning && d[0].line == 4 && d[0].message.contains("past the right of its row"), "{d:?}");
    let (_, d) = pages("deck page 800 400
slide align left
  text \"Supercalifragilistic\" size 40 w 100
");
    assert!(d.len() == 1 && d[0].warning && d[0].message.contains("of width"), "{d:?}");
    let (_, d) = pages("deck page 800 400
slide align left
  row w 100 clip
    text \"Supercalifragilistic\" size 40
");
    assert!(d.is_empty(), "a clip cuts it on purpose: {d:?}");
    let (_, d) = pages("deck page 800 400
slide align left
  column w 300
    text \"Super cali fragi listic\" size 40
");
    assert!(d.is_empty(), "words that wrap fit: {d:?}");
}

#[test]
fn every_character_is_its_own_glyph_so_the_preview_places_it_like_the_pdf() {
    let (p, d) = pages("slide
  text \"fits office flow\" font \"Space Grotesk\" size 64
");
    assert!(d.is_empty(), "{d:?}");
    for i in items(&p[0]) {
        if let Item::Text(t) = i {
            assert_eq!(t.glyphs.len(), t.text.chars().count(), "no ligature: {:?}", t.text);
        }
    }
}

#[test]
fn balance_evens_the_lines_and_a_lone_last_word_is_reported() {
    let src = |extra: &str| format!("deck page 1000 400
slide align left
  text \"abcd efgh ijkl mnop q\" font \"JetBrains Mono\" size 56 w 672{extra}
");
    let (p, d) = pages(&src(""));
    let runs: Vec<&TextRun> = p[0].root.children[0].items.iter().filter_map(|i| if let Item::Text(t) = i { Some(t) } else { None }).collect();
    assert_eq!(runs.last().map(|t| t.text.trim()), Some("q"), "{runs:?}");
    assert!(d.len() == 1 && d[0].warning && d[0].message.contains("one word"), "{d:?}");
    let (_, d) = pages("slide
  text \"Sales Performance:\\nYearly\\nComparison\" size 80
");
    assert!(d.is_empty(), "lines broken by hand are the author's: {d:?}");
    let (p, d) = pages(&src(" balance"));
    assert!(d.is_empty(), "{d:?}");
    let baselines: Vec<f32> = p[0].root.children[0].items.iter().filter_map(|i| if let Item::Text(t) = i { Some(t.baseline) } else { None }).collect();
    let last = baselines.iter().cloned().fold(f32::MIN, f32::max);
    let last_line: String = p[0].root.children[0].items.iter().filter_map(|i| if let Item::Text(t) = i { (t.baseline == last).then(|| t.text.clone()) } else { None }).collect();
    assert!(last_line.trim().contains(' '), "balanced, the last line holds more than one word: {last_line:?}");
    let (p, d) = pages("deck page 1000 400
slide align left
  text \"Two\\ km from the motorway exit\" size 40 w 210
");
    assert!(d.is_empty(), "{d:?}");
    let first: String = p[0].root.children[0].items.iter().filter_map(|i| if let Item::Text(t) = i { Some(t.text.clone()) } else { None }).next().unwrap_or_default();
    assert!(first.contains("Two") && first.contains("km"), "a backslash before a space keeps the two words together: {first:?}");
}

#[test]
fn strike_crosses_the_words_and_accent_can_change_on_a_slide() {
    let (p, d) = pages("deck accent #FF0000\nslide\n  text \"Price \" size 60\n    span \"12.00\" strike\nslide accent #FFFFFF fill #000000 color #CCCCCC\n  text \"plain *bright*\"\n  text \"x *y*\" accent #00FF00\n");
    assert!(d.is_empty(), "{d:?}");
    let text = &p[0].root.children[0];
    let run = text.items.iter().find_map(|i| if let Item::Text(t) = i { (t.text == "12.00").then_some(t) } else { None }).expect("a run");
    let line = text.items.iter().find_map(|i| if let Item::Rect { x, y, h, .. } = i { Some((*x, *y, *h)) } else { None }).expect("a line");
    assert!((line.0 - run.x).abs() < 0.5 && line.1 < run.baseline - 10.0 && line.1 > run.baseline - 40.0 && line.2 < 8.0, "across the middle of the letters: {line:?} {run:?}");
    let colour = |n: &Node, word: &str| n.items.iter().find_map(|i| if let Item::Text(t) = i { (t.text == word).then_some(t.color) } else { None });
    assert_eq!(colour(&p[1].root.children[0], "bright"), Some([255, 255, 255, 255]), "the slide's accent");
    assert_eq!(colour(&p[1].root.children[1], "y"), Some([0, 255, 0, 255]), "the text's own");
}

#[test]
fn figures_line_up_when_tabular_and_low_contrast_is_reported() {
    let width = |extra: &str| {
        let (p, d) = pages(&format!("slide align left\n  text \"111\" size 60{extra}\n  text \"888\" size 60{extra}\n"));
        assert!(d.is_empty(), "{d:?}");
        (p[0].root.children[0].bounds.2, p[0].root.children[1].bounds.2)
    };
    let (one, eight) = width("");
    assert!(one < eight, "Inter's figures are proportional: {one} {eight}");
    let (one, eight) = width(" figures tabular");
    assert_eq!(one, eight, "tabular figures are all as wide");
    let (_, d) = pages("slide fill #FFFFFF\n  text \"pale\" color #DDDDDD\n  text \"fine\" color #555555\n  stack w 400 h 200\n    rect fill #0B3D2E\n    text \"dark on dark\" color #144D3A place center\n  stack w 300 h 300\n    arc thick 30 fill #111111\n    text \"62%\" color #111111 place center\n  ellipse at 1200 600 w 400 h 400 fill #F3EBDD\n  text \"logo\" at 1300 750 color #2E5E3A\n");
    let low: Vec<usize> = d.iter().filter(|d| d.message.contains("contrast")).map(|d| d.line).collect();
    assert_eq!(low, [2, 6], "in a ring's hole, or placed over a light disc, dark text reads: {d:?}");
}

/// The lines that carry a contrast warning, and the first such message.
fn contrast_lines(d: &[Diagnostic]) -> (Vec<usize>, String) {
    let low: Vec<&Diagnostic> = d.iter().filter(|d| d.message.contains("contrast")).collect();
    (low.iter().map(|d| d.line).collect(), low.first().map(|d| d.message.clone()).unwrap_or_default())
}

#[test]
fn a_text_is_judged_against_what_is_drawn_under_it_in_the_flow_too() {
    let (_, d) = pages("deck page 1920 1080 font \"Inter\"
slide fill #FF0000 padding 100
  rect at 0 0 w 1920 h 1080 fill #FFFFFF
  text \"red on white, shown fine\" size 60 color #FF0000
  text \"white on white, invisible\" size 60 color #FFFFFF
");
    let (low, message) = contrast_lines(&d);
    assert_eq!(low, [5], "{d:?}");
    assert!(message.contains("#FFFFFF on #FFFFFF, 1.0:1"), "the colours are in the message: {message}");
    let (_, d) = pages("slide fill #FFFFFF
  text \"dark\" color #1C1C1C
  stack w 800 h 300
    row at 0 0 w 800 h 300 fill #0B3D2E
      rect w 10 h 10 fill #0B3D2E
    text \"lost\" color #144D3A place center
    text \"bright\" color #F0F0F0 place center
  column fill #0B3D2E
    row
      text \"lost too\" color #144D3A
");
    assert_eq!(contrast_lines(&d).0, [6, 10], "a fill in a row, placed with at, and one in an ancestor of a row: {d:?}");
}

/// A PNG of the given pixels, each as red, green, blue, alpha.
fn png_of(width: u32, pixels: &[[u8; 4]]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, pixels.len() as u32 / width);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().and_then(|mut w| w.write_image_data(&pixels.concat())).expect("a PNG");
    out
}

#[test]
fn a_picture_is_judged_by_its_pixels_where_it_lies_under_a_text_and_a_photograph_is_not() {
    let dark = [17, 17, 17, 255];
    let none = [0, 0, 0, 0];
    let files = HashMap::from([
        ("dark.png".to_string(), png_of(1, &[dark])),
        ("clear.png".to_string(), png_of(1, &[none])),
        ("split.png".to_string(), png_of(2, &[dark, none])),
        ("tall.jpg".to_string(), include_bytes!("../testdata/tall.jpg").to_vec()),
    ]);
    let compile = |src: &str| crate::compile(src, &files, &mut FontSet::new()).diagnostics;
    let d = compile(
        "slide fill #FFFFFF
  image \"dark.png\" at 0 0 w 1000 h 300
  text \"dark on a dark picture\" at 100 100 size 60 color #222222
  text \"white on it\" at 100 200 size 60 color #FFFFFF
  image \"clear.png\" at 0 400 w 1000 h 300
  text \"white on a clear picture over white\" at 100 450 size 60 color #FFFFFF
  image \"tall.jpg\" at 1100 0 w 500 h 500
  text \"on a photograph\" at 1150 100 size 60 color #FFFFFF
",
    );
    assert_eq!(contrast_lines(&d).0, [3, 6], "a transparent picture shows what is under it, a photograph is not judged: {d:?}");
    let d = compile(
        "slide fill #FFFFFF
  image \"split.png\" at 0 0 w 1000 h 500
  text \"left\" at 100 200 size 60 color #222222
  text \"right\" at 700 200 size 60 color #222222
  image \"split.png\" at 0 600 w 1000 h 500 rotate 180
  text \"left\" at 100 800 size 60 color #222222
  text \"right\" at 700 800 size 60 color #222222
  rect at 100 300 w 600 h 100 fill #FFFFFF
  text \"white on white over a picture\" at 110 310 size 40 color #FFFFFF
",
    );
    assert_eq!(contrast_lines(&d).0, [3, 7, 9], "turned half way round, the dark half is on the right: {d:?}");
}

#[test]
fn a_text_on_a_gradient_is_judged_at_the_colour_the_gradient_has_where_the_words_are() {
    let (_, d) = pages("slide fill #FFFFFF
  rect at 0 0 w 1920 h 1080 fill gradient(90, #000000, #FFFFFF)
  text \"left\" at 100 300 size 60 color #111111
  text \"right\" at 1700 300 size 60 color #111111
  text \"left, light\" at 100 500 size 60 color #FFFFFF
  text \"right, light\" at 1700 500 size 60 color #FFFFFF
  ellipse at 800 700 w 400 h 400 fill radial(#FFFFFF, #000000)
  text \"mid\" at 960 880 size 40 color #EEEEEE
");
    assert_eq!(contrast_lines(&d).0, [3, 6, 8], "{d:?}");
}

#[test]
fn a_text_over_the_edge_of_a_shape_is_judged_on_the_part_where_most_of_it_lies_worst() {
    let (_, d) = pages("slide fill #FFFFFF
  rect at 0 0 w 300 h 1080 fill #111111
  text \"dark words that begin on the dark shape\" at 100 300 size 60 color #111111
  text \"dark words that touch the shape by a letter\" at 280 500 size 60 color #111111
");
    assert_eq!(contrast_lines(&d).0, [3], "{d:?}");
}

#[test]
fn a_see_through_fill_lets_what_is_below_it_show_and_a_clip_cuts_what_it_covers() {
    let (_, d) = pages("slide fill #000000
  rect at 0 0 w 1000 h 400 fill alpha(#FFFFFF, 0.9)
  text \"white on nearly white\" at 100 100 size 60 color #FFFFFF
  text \"white on black\" at 100 600 size 60 color #FFFFFF
  column at 1200 100 w 300 h 300 clip
    rect w 600 h 600 shrink 0 fill #FFFFFF
  text \"outside the clip\" at 1550 300 size 40 color #FFFFFF
");
    assert_eq!(contrast_lines(&d).0, [3], "{d:?}");
}

#[test]
fn what_a_rotated_element_holds_is_judged_in_its_own_frame() {
    let (_, d) = pages("slide fill #FFFFFF
  column at 100 100 w 400 h 200 fill #0B3D2E rotate 10
    text \"lost\" color #144D3A
    text \"bright\" color #FFFFFF
  text \"on the page\" at 600 100 color #1C1C1C
");
    assert_eq!(contrast_lines(&d).0, [3], "{d:?}");
}

#[test]
fn a_body_sentence_is_no_title_and_a_hand_broken_line_that_wraps_says_why() {
    let (_, d) = pages("deck page 1000 600
slide align left
  text \"of the wells drilled since 2019 still work\" size 48 w 700
");
    assert!(d.is_empty(), "{d:?}");
    let (_, d) = pages("deck page 1400 900
slide align left
  text \"Clean water:\\nwhat you made possible\" size 132 w 1100
");
    assert!(d.len() == 1 && d[0].message.contains("broken by hand is wider"), "{d:?}");
}

#[test]
fn a_text_with_padding_breaks_its_lines_inside_it() {
    let (p, d) = pages("slide padding 100
  row gap 40
    column grow 1
      text \"Tools and accounts, and your mentor is assigned\" size 36 padding 0 40 0 0
    column grow 1
      text \"x\" size 36
");
    assert!(d.is_empty(), "{d:?}");
    assert!(p[0].root.children[0].children[0].children[0].bounds.3 > 80.0, "two lines, and a box for two");
}

#[test]
fn a_text_draws_its_box_under_its_words() {
    let (p, d) = pages("deck page 400 300\nslide\n  text \"Chip\" padding 10 20 fill #FFCC00 stroke #000000 radius 20\n");
    assert!(d.is_empty(), "{d:?}");
    let boxed = items(&p[0]).iter().position(|i| matches!(i, Item::Rect { fill: Some(_), stroke: Some(_), radius: [20.0, 20.0, 20.0, 20.0], .. }));
    let words = items(&p[0]).iter().position(|i| matches!(i, Item::Text(_)));
    assert!(matches!((boxed, words), (Some(b), Some(w)) if b < w), "{:?}", items(&p[0]));
}

#[test]
fn what_the_fonts_cannot_draw_is_reported() {
    let (_, d) = pages("slide\n  text \"Coffee ☕\"\n");
    assert!(d.len() == 1 && d[0].warning && d[0].message.contains('☕'), "{d:?}");
    let (_, d) = pages("slide\n  text \"Serif\" font \"Instrument Serif\" weight bold\n");
    assert!(d.len() == 1 && d[0].warning && d[0].message.contains("Instrument Serif"), "{d:?}");
    let (_, d) = pages("slide\n  text \"Sans **bold**\" weight semibold\n  text \"Serif *italic*\" font \"Instrument Serif\" italic\n");
    assert!(d.is_empty(), "{d:?}");
}

#[test]
fn a_missing_weight_lists_the_weights_the_family_has() {
    let (_, d) = pages("slide\n  text \"Serif\" font \"Instrument Serif\" weight bold\n");
    assert_eq!(d[0].message, "\"Instrument Serif\" has no weight 700 face: this text is drawn in weight 400; the family has only 400, 400 italic");
    let (_, d) = pages("slide\n  text \"Grotesk\" font \"Space Grotesk\" italic\n");
    assert!(d[0].message.ends_with("the family has only 400, 500, 700"), "{d:?}");
}

#[test]
fn a_text_past_the_edge_says_which_side_by_how_much_and_which_text() {
    let (_, d) = pages("deck page 400 300\nslide\n  text \"past the edge\" at 350 0\n");
    let edge = d.iter().find(|x| x.message.contains("edge")).expect("a warning");
    assert!(edge.message.starts_with("this text \"past the edge\" goes ") && edge.message.ends_with(" px past the right edge of the slide"), "{}", edge.message);
    let (_, d) = pages("deck page 400 300\nslide\n  text \"up\" at 10 -20 size 16\n");
    assert!(d[0].message.starts_with("this text \"up\" goes ") && d[0].message.ends_with(" px past the top edge of the slide"), "{}", d[0].message);
}

#[test]
fn a_low_contrast_warning_names_the_words_it_is_about() {
    let (_, d) = pages("deck accent #FF6A13\nslide padding 80\n  stack w 1000 h 300\n    rect fill #FF6A13\n    text \"Plain and *emphasis* here\" color #FFFFFF size 40 place center\n");
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].message, "this text has too little contrast with its background, #FF6A13 on #FF6A13, 1.0:1 (the words \"emphasis\"); 3:1 or more reads: change the color of those words or of what is behind them");
    let (_, d) = pages("slide fill #FFFFFF\n  text \"one two three four five six seven eight\" color #FFFFFF size 40\n");
    assert!(d[0].message.contains("(the words \"one two three four five six…\")"), "{d:?}");
}

fn with_images(src: &str) -> (Vec<Page>, Vec<Diagnostic>) {
    let mut fonts = FontSet::new();
    let files: HashMap<String, Vec<u8>> = HashMap::from([("wide.png".to_string(), include_bytes!("../testdata/wide.png").to_vec()), ("tall.jpg".to_string(), include_bytes!("../testdata/tall.jpg").to_vec())]);
    let c = crate::compile(src, &files, &mut fonts);
    (c.pages, c.diagnostics)
}

type Bounds = (f32, f32, f32, f32);

/// Each picture: its box, and where the picture is drawn.
fn images(p: &Page) -> Vec<(Bounds, Bounds)> {
    items(p).iter().filter_map(|i| if let Item::Image { bbox, draw, .. } = i { Some((*bbox, *draw)) } else { None }).collect()
}

#[test]
fn an_image_keeps_its_proportions_and_fills_its_box_as_fit_says() {
    let (p, d) = with_images("deck page 1000 1000
slide align left
  image \"wide.png\" w 400
  image \"wide.png\" w 100 h 100
  image \"wide.png\" w 100 h 100 fit contain radius 12
  image \"tall.jpg\" h 100
");
    assert!(d.is_empty(), "{d:?}");
    let im = images(&p[0]);
    assert_eq!(im[0], ((0.0, 0.0, 400.0, 200.0), (0.0, 0.0, 400.0, 200.0)), "the height follows the picture");
    assert_eq!(im[1], ((0.0, 200.0, 100.0, 100.0), (-50.0, 200.0, 200.0, 100.0)), "cover: filled, the sides cut");
    assert_eq!(im[2], ((0.0, 300.0, 100.0, 100.0), (0.0, 325.0, 100.0, 50.0)), "contain: all of it, centred");
    assert_eq!(im[3].0, (0.0, 400.0, 50.0, 100.0));
}

#[test]
fn an_image_with_no_room_is_reported() {
    let (_, d) = with_images("slide
  row
    image \"wide.png\"
");
    assert!(d.len() == 1 && d[0].warning && d[0].message.contains("no room"), "{d:?}");
}

#[test]
fn a_photo_never_makes_its_container_grow() {
    let (p, d) = with_images("deck page 800 400
slide padding 20
  stack grow 1 clip radius 10
    image \"tall.jpg\"
");
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(p[0].root.children[0].bounds, (20.0, 20.0, 760.0, 360.0), "the stack keeps the room it was given");
    assert_eq!(images(&p[0])[0].0, (20.0, 20.0, 760.0, 360.0), "the photo fills it, cut by cover");
    let (p, d) = with_images("deck page 800 400
slide padding 20
  column grow 1
    image \"tall.jpg\"
");
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(p[0].root.children[0].bounds, (20.0, 20.0, 760.0, 360.0), "a column too");
    assert_eq!(images(&p[0])[0].0, (20.0, 20.0, 760.0, 360.0), "the photo gives up height before the slide does");
    let (p, d) = with_images("deck page 800 400
slide align left
  column w 300
    image \"wide.png\"
  row h 100
    image \"wide.png\"
");
    assert!(d.is_empty(), "{d:?}");
    let im = images(&p[0]);
    assert_eq!(im[0].0, (0.0, 0.0, 300.0, 150.0), "across a column: the width it gets, the height of its proportions");
    assert_eq!(im[1].0, (0.0, 150.0, 200.0, 100.0), "in a row: the height it gets, the width of its proportions");
}

#[test]
fn an_image_draws_its_fill_under_and_its_stroke_over() {
    let (p, d) = with_images("deck page 400 400
slide
  image \"wide.png\" w 100 h 100 fit contain fill #FF0000 stroke #000000 4 radius 8
");
    assert!(d.is_empty(), "{d:?}");
    let all = &p[0].root.children[0].items;
    assert!(
        matches!(all.as_slice(), [Item::Rect { fill: Some(_), stroke: None, radius: [8.0, 8.0, 8.0, 8.0], .. }, Item::Image { .. }, Item::Rect { fill: None, stroke: Some(Stroke { width: 4.0, .. }), radius: [8.0, 8.0, 8.0, 8.0], .. }]),
        "{all:?}"
    );
}

#[test]
fn place_moves_a_child_in_a_stack_along_the_named_axis_only() {
    let (p, d) = pages("deck page 800 400
slide
  stack grow 1
    rect w 100 fill #000 place left
    rect h 100 fill #000 place bottom
    rect w 100 h 100 fill #000 place center
");
    assert!(d.is_empty(), "{d:?}");
    let r = rects(&p[0]);
    assert_eq!(r[1], (0.0, 0.0, 100.0, 400.0), "left, and still stretched down");
    assert_eq!(r[2], (0.0, 300.0, 800.0, 100.0), "at the bottom, and still stretched across");
    assert_eq!(r[3], (350.0, 150.0, 100.0, 100.0));
}

#[test]
fn place_stretch_fills_the_parent_across() {
    let (p, d) = pages("deck page 800 400
slide align center
  rect h 10 fill #000 place stretch
  stack w 200 h 100 align left valign top
    rect fill #000 place stretch
");
    assert!(d.is_empty(), "{d:?}");
    let r = rects(&p[0]);
    assert_eq!(r[1], (0.0, 0.0, 800.0, 10.0));
    assert_eq!(r[2], (300.0, 10.0, 200.0, 100.0));
    let (_, d) = pages("slide\n  stack\n    rect place fill fill #000\n");
    assert!(d.len() == 1 && d[0].message.contains("place stretch"), "{d:?}");
}

#[test]
fn a_clip_silences_the_slide_edge_and_a_warning_is_said_once() {
    let (_, d) = pages("deck page 400 300
slide clip
  text \"past the edge\" at 350 0
");
    assert!(d.is_empty(), "the clip cuts it on purpose: {d:?}");
    let (_, d) = pages("deck page 400 300
slide
  for i in range(3)
    text \"past the edge\" at 350 0
");
    assert_eq!(d.len(), 1, "{d:?}");
}

fn runs(n: &Node) -> Vec<(String, f32, f32)> {
    n.items.iter().filter_map(|i| if let Item::Text(t) = i { Some((t.text.clone(), t.x, t.baseline)) } else { None }).collect()
}

#[test]
fn a_list_puts_a_marker_before_each_item_and_a_list_inside_it_one_step_in() {
    let (p, d) = pages("deck page 1000 600
slide align left
  list gap 10 20 size 40
    text \"One\"
    text \"Two\"
    list marker number #FF0000
      for s in [\"Sub a\", \"Sub b\"]
        text s
    text \"Three\"
");
    assert!(d.is_empty(), "{d:?}");
    let list = &p[0].root.children[0];
    let marks = runs(list);
    assert_eq!(marks.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["•", "•", "•"]);
    let items: Vec<&Node> = list.children.iter().collect();
    assert_eq!(items.iter().map(|n| n.kind).collect::<Vec<_>>(), ["text", "text", "list", "text"]);
    let first = runs(items[0])[0].clone();
    assert_eq!(first.2, marks[0].2, "the marker sits on the baseline of the item's first line");
    assert!(marks[0].1 + 20.0 <= first.1, "the second gap is between marker and item: {marks:?} {first:?}");
    assert!(items.iter().all(|n| n.bounds.0 == items[0].bounds.0), "every item starts at the same x");
    assert!(items[1].bounds.1 >= items[0].bounds.1 + items[0].bounds.3 + 10.0, "the first gap is between items");
    let sub = runs(items[2]);
    assert_eq!(sub.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["1.", "2."]);
    assert!(items[2].children[0].bounds.0 > items[0].bounds.0, "the inner list is one step in");
    assert!(items[2].items.iter().all(|i| matches!(i, Item::Text(t) if t.color == [255, 0, 0, 255])), "the marker takes its colour");
    assert!(items[3].bounds.1 > items[2].bounds.1, "the inner list takes its own row, unmarked");
    let (p, d) = pages("slide\n  list marker none\n    text \"plain\"\n");
    assert!(d.is_empty() && runs(&p[0].root.children[0]).is_empty(), "{d:?}");
}

#[test]
fn a_table_lines_up_its_cells_across_rows_and_paints_each_row_whole() {
    let (p, d) = pages("deck page 1000 600
slide
  table [2, 1] w 600 valign middle
    row fill #000000 color #FFFFFF
      text \"Plan\" padding 10
      text \"Price\" padding 10 place right
    line stroke #DDDDDD 1
    row
      text \"Starter plan with a long name that has to wrap onto more lines than one\" padding 10
      text \"$9\" padding 10
");
    assert!(d.is_empty(), "{d:?}");
    let table = &p[0].root.children[0];
    assert_eq!(table.children.iter().map(|n| n.kind).collect::<Vec<_>>(), ["row", "line", "row"]);
    let (head, rule, body) = (&table.children[0], &table.children[1], &table.children[2]);
    assert_eq!((head.bounds.0, head.bounds.2), (0.0, 600.0), "a row spans the table");
    assert!(matches!(head.items.as_slice(), [Item::Rect { w: 600.0, fill: Some(_), .. }]), "{:?}", head.items);
    assert_eq!((rule.bounds.2, rule.bounds.1), (600.0, head.bounds.1 + head.bounds.3), "a line between rows spans the table");
    let cell = |r: &Node, i: usize| r.children[i].bounds;
    assert_eq!((cell(head, 0).0, cell(body, 0).0, cell(body, 1).0), (0.0, 0.0, 400.0), "columns by weight, the same in every row");
    assert!(cell(head, 1).0 + cell(head, 1).2 == 600.0 && cell(head, 1).2 < 200.0, "place right moves a cell in its column: {:?}", cell(head, 1));
    assert!(cell(body, 0).3 > 2.0 * cell(body, 1).3, "the long cell wraps");
    let mid = |b: (f32, f32, f32, f32)| b.1 + b.3 / 2.0;
    assert!((mid(cell(body, 0)) - mid(cell(body, 1))).abs() < 0.5, "valign middle on the table centres the cells of a row");
    assert_eq!(runs(&head.children[0])[0].0, "Plan");
    let (_, d) = pages("slide\n  table [1, 1]\n    row\n      text \"a\"\n      text \"b\"\n      text \"c\"\n");
    assert!(d.len() == 1 && d[0].line == 3 && d[0].message.contains("3 cells") && d[0].message.contains("2 columns"), "{d:?}");
}

#[test]
fn a_grid_fills_down_its_columns_when_it_flows_down() {
    let (p, d) = pages("deck page 400 400
slide align left
  grid 2 w 200 flow down
    for i in range(5)
      rect h 10 fill #000000
");
    assert!(d.is_empty(), "{d:?}");
    let r: Vec<(f32, f32)> = rects(&p[0]).iter().skip(1).map(|r| (r.0, r.1)).collect();
    assert_eq!(r, [(0.0, 0.0), (0.0, 10.0), (0.0, 20.0), (100.0, 0.0), (100.0, 10.0)]);
    let (_, d) = pages("slide\n  grid 2 flow sideways\n    rect\n");
    assert!(d[0].message.contains("across or down"), "{d:?}");
}

#[test]
fn notes_are_what_the_speaker_says_and_are_not_drawn() {
    let (p, d) = pages("slide\n  notes \"Start with the number.\"\n  text \"40\"\n  notes \"Then the {1 + 1} reasons.\"\nslide\n  text \"b\"\n");
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(p[0].notes, ["Start with the number.", "Then the 2 reasons."]);
    assert!(p[1].notes.is_empty());
    assert_eq!(p[0].root.children.len(), 1, "notes are not drawn");
    let (p, d) = pages("def kpi(v)\n  text v\n  notes \"Say {v}.\"\nslide\n  kpi \"4\"\n");
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(p[0].notes, ["Say 4."], "a definition can speak for the slide it is on");
    let (_, d) = pages("def part()\n  notes \"x\"\nslide\n  column\n    part\npart\n");
    assert!(d.len() == 1 && d[0].message.contains("inside a slide"), "a definition with notes used outside a slide: {d:?}");
    let (_, d) = pages("slide\n  notes \"x\" size 20\n");
    assert!(d.len() == 1 && d[0].message.contains("only their words"), "{d:?}");
    let (_, d) = pages("slide\n  notes 4\n");
    assert!(d.len() == 1 && d[0].message.contains("in quotes"), "{d:?}");
}

#[test]
fn a_shadow_follows_the_shape_of_a_line_a_poly_an_arc_and_an_ellipse() {
    let (p, d) = pages("deck page 800 400
slide
  poly [[0, 1], [1, 0]] w 400 h 200 stroke #22D3EE 6 shadow 24 0 #22D3EE80
  ellipse w 100 h 100 fill #FFFFFF shadow 20
");
    assert!(d.is_empty(), "{d:?}");
    let glow = &p[0].root.children[0].items;
    let (layers, line) = glow.split_at(glow.len() - 1);
    assert!(matches!(line, [Item::Path { stroke: Some(Stroke { width: 6.0, .. }), .. }]), "the line itself last: {line:?}");
    assert!(!layers.is_empty() && layers.iter().all(|i| matches!(i, Item::Path { fill: None, stroke: Some(_), .. })), "layers along the line: {layers:?}");
    assert!(matches!(layers[0], Item::Path { stroke: Some(Stroke { width, .. }), .. } if width > 6.0 + 24.0), "the widest as wide as the line and the blur on both sides: {:?}", layers[0]);
    let Item::Path { cmds, .. } = &layers[0] else { unreachable!() };
    let Item::Path { cmds: own, .. } = &line[0] else { unreachable!() };
    assert_eq!(cmds, own, "with no offset the glow sits on the line");
    let dot = &p[0].root.children[1].items;
    assert!(dot[..dot.len() - 1].iter().all(|i| matches!(i, Item::Ellipse { fill: Some(_), .. })), "an ellipse casts a round shadow: {dot:?}");
}

#[test]
fn a_shadow_is_as_dark_as_its_colour_and_fades_on_both_sides_of_the_edge() {
    let (p, d) = pages("deck page 800 400
slide
  rect w 200 h 100 fill #FFFFFF shadow 40 0 #00000080
  ellipse w 100 h 100 fill #FFFFFF shadow 40 20 #00000080
");
    assert!(d.is_empty(), "{d:?}");
    for (el, own) in p[0].root.children.iter().zip([200.0, 100.0]) {
        let layers = &el.items[..el.items.len() - 1];
        let alpha = |i: &Item| match i {
            Item::Rect { fill: Some(Paint::Solid(c)), w, .. } | Item::Ellipse { fill: Some(Paint::Solid(c)), w, .. } => (c[3] as f32 / 255.0, *w),
            other => panic!("a filled layer: {other:?}"),
        };
        let core = 1.0 - layers.iter().map(|i| 1.0 - alpha(i).0).product::<f32>();
        assert!((core - 0.5).abs() < 0.02, "where every layer overlaps, the shadow is as dark as its colour: {core}");
        let widths: Vec<f32> = layers.iter().map(|i| alpha(i).1).collect();
        assert!(widths.iter().any(|w| *w < own - 30.0), "the shadow fades inside the edge too: {widths:?}");
        assert!(widths.iter().any(|w| *w > own + 60.0), "and outside it, about as far as the blur: {widths:?}");
    }
    let (p, _) = pages("slide\n  line w 400 stroke #22D3EE 6 shadow 24 0 #22D3EE\n");
    let Item::Path { stroke: Some(Stroke { paint: Paint::Solid(c), .. }), .. } = p[0].root.children[0].items[0] else { panic!("a glow layer") };
    assert!(c[3] < 32, "an opaque glow still fades out at its widest: {c:?}");
}

#[test]
fn lists_photos_rows_dashes_and_corners_draw_as_written() {
    let (p, d) = pages("slide\n  list marker number\n    text \"a\" underline\n    text \"b\"\n");
    assert!(d.is_empty(), "{d:?}");
    assert!(!p[0].root.children[0].items.iter().any(|i| matches!(i, Item::Rect { .. })), "a marker is not underlined");

    for src in ["deck page 800 400\nslide\n  stack grow 1 align center valign middle\n    image \"wide.png\"\n", "deck page 800 400\nslide\n  stack grow 1\n    image \"wide.png\" place center\n"] {
        let (p, d) = with_images(src);
        assert!(d.is_empty(), "{src}: {d:?}");
        assert_eq!(images(&p[0])[0].0, (0.0, 0.0, 800.0, 400.0), "{src}: a photo with no size fills its stack");
    }

    let (_, d) = pages("slide\n  table [1, 1] w 500\n    row fill #EEEEEE padding 8\n      text \"a\"\n");
    assert!(d.len() == 1 && !d[0].warning && d[0].message.contains("padding"), "a row of a table takes no padding: {d:?}");
    let (_, d) = pages("slide\n  rect w 100 h 100 fill #000000 dash 5\n");
    assert!(d.len() == 1 && d[0].warning && d[0].message.contains("no stroke"), "{d:?}");
    let (p, d) = pages("slide\n  line w 100 stroke #000000 4 dash 6 4 shadow 10 0\n");
    assert!(d.is_empty() && items(&p[0]).iter().all(|i| !matches!(i, Item::Path { stroke: Some(Stroke { dash: None, .. }), .. })), "a dashed line glows in dashes");
    let (_, d) = pages("slide\n  plot w 400 h 200 xrange 0 4 yrange 0 100\n    rect at 1 0 2 50 w 40 fill #000000\n");
    assert!(d.len() == 1 && d[0].message.contains("two points"), "{d:?}");
    let (_, d) = pages("slide\n  plot w 400 h 200 xrange 0 4 yrange 0 100\n    rect at 1 0 1 50 fill #000000\n");
    assert!(d.len() == 1 && d[0].warning && d[0].message.contains("no width"), "{d:?}");
    let (_, d) = pages("slide
  stack w 400 h 400 align center valign middle
    arc thick 20 fill #000000
");
    assert!(d.len() == 1 && d[0].message.contains("this arc has no"), "an arc with no size draws nothing: {d:?}");
}

#[test]
fn grid_weights_are_exact_and_a_sized_shape_keeps_its_size() {
    let (p, d) = pages("deck page 1200 400
slide align left
  grid [38, 31, 14, 17] w 1000
    text \"Staff\" size 30
    text \"Flour\" size 30
    text \"Rent and energy\" size 30
    text \"Margin\" size 30
    text \"38%\" size 96
    text \"31%\" size 96
    text \"14%\" size 96
    text \"17%\" size 96
  row w 300 gap 20
    rect w 36 h 36 fill #000000
    text \"A long label that has to wrap in the room that is left\" size 30
");
    let widths: Vec<f32> = p[0].root.children[0].children.iter().take(4).map(|c| c.bounds.2).collect();
    assert_eq!(widths, [380.0, 310.0, 140.0, 170.0], "the weights hold even when a word is wider than its share");
    assert_eq!(d.iter().map(|d| (d.line, d.message.contains("spills out of its box"))).collect::<Vec<_>>(), [(10, true), (11, true)], "and what does not fit is reported");
    assert_eq!(p[0].root.children[1].children[0].bounds.2, 36.0, "a shape given a width keeps it");
    let (p, d) = pages("deck page 1200 400
slide align left
  row w 1000
    column grow 3 fill #000000
      text \"41,000\" size 300
    column grow 2 fill #FFFFFF
      text \"pupils\" size 30
");
    let widths: Vec<f32> = p[0].root.children[0].children.iter().map(|c| c.bounds.2).collect();
    assert_eq!(widths, [600.0, 400.0], "grow shares the whole row by weight, not what its content leaves: {d:?}");
    assert!(d.iter().any(|d| d.line == 5 && d.message.contains("spills")), "{d:?}");
}

#[test]
fn a_column_with_max_w_in_a_stack_is_as_tall_as_its_text() {
    let (p, d) = pages("slide
  stack grow 1
    column place bottom_left padding 0 112 120 112 max_w 1100
      text \"Your first week in customer support\" size 120 weight bold leading 1.02 balance
");
    assert!(d.is_empty(), "{d:?}");
    let column = &p[0].root.children[0].children[0];
    assert_eq!(column.bounds.2, 1100.0);
    assert!(column.children[0].bounds.3 > 480.0, "four lines of 122 px: {:?}", column.children[0].bounds);
}

#[test]
fn what_in_the_flow_overflows_its_parent_is_reported() {
    let (_, d) = pages("deck page 800 400
slide padding 40
  grid 5 gap 10
    for i in range(40)
      ellipse w 56 h 56 fill #000000
");
    assert!(d.iter().any(|d| d.line == 3 && d.message.contains("px past the bottom of its slide")), "the grid is taller than the slide's room: {d:?}");
    let (_, d) = pages("deck page 800 400
slide
  stack w 200 h 200
    ellipse w 200 h 200 fill #000000
    text \"-34%\" size 150 place center
");
    assert!(d.iter().any(|d| d.line == 5 && d.message.contains("past the right of its stack")), "{d:?}");
    let (_, d) = pages("deck page 800 400
slide
  rect at 700 300 w 300 h 300 fill #000000
  stack w 200 h 200 clip
    ellipse w 400 h 400 fill #000000
  plot w 200 h 200 xrange 0 1 yrange 0 1
    rect at 0.5 0.5 w 400 h 10 fill #000000
");
    assert!(d.is_empty(), "placed, cut or plotted, it may stand out: {d:?}");
}

#[test]
fn a_full_ring_has_no_seam_and_radius_rounds_the_ends_of_an_arc() {
    let path = |src: &str| {
        let (p, d) = pages(src);
        assert!(d.is_empty(), "{d:?}");
        match &p[0].root.children[0].items[..] {
            [Item::Path { cmds, .. }] => cmds.clone(),
            other => panic!("{other:?}"),
        }
    };
    let lines = |c: &[Cmd]| c.iter().filter(|c| matches!(c, Cmd::Line(..))).count();
    let closes = |c: &[Cmd]| c.iter().filter(|c| matches!(c, Cmd::Close)).count();
    let ring = path("slide\n  arc w 200 h 200 thick 20 fill #000000\n");
    assert_eq!((lines(&ring), closes(&ring)), (0, 2), "two whole circles, one inside the other: {ring:?}");
    let disc = path("slide\n  arc w 200 h 200 fill #000000\n");
    assert_eq!((lines(&disc), closes(&disc)), (0, 1), "{disc:?}");
    let square = path("slide\n  arc w 200 h 200 from 0 to 90 thick 20 fill #000000\n");
    assert_eq!(lines(&square), 1, "square ends: {square:?}");
    let round = path("slide\n  arc w 200 h 200 from 0 to 90 thick 20 radius 10 fill #000000\n");
    assert_eq!(lines(&round), 0, "round ends: {round:?}");
    let Some(Cmd::Move(x, y)) = round.first() else { panic!() };
    assert!((x - 100.0).abs() < 0.1 && (y - 0.0).abs() < 0.1, "it starts at the top: {round:?}");
}

#[test]
fn scale_draws_an_element_and_what_it_holds_and_the_layout_sees_the_scaled_size() {
    let src = "deck page 800 400
slide
  row gap 10
    stack w 200 h 100 scale 0.5 fill #000
      rect at 100 50 w 100 h 50 radius 10 fill #f00 stroke #fff 4 dash 8 4
      text \"Hi\" size 40 color #fff
    rect w 30 h 30 fill #00f
  rect at 300 200 w 10 h 10 scale 2 fill #0f0
def badge(d)
  stack w d h d
    ellipse fill #000
slide
  badge 100 scale 1.5
";
    let (p, d) = pages(src);
    assert!(d.is_empty(), "{d:?}");
    let row = &p[0].root.children[0];
    assert_eq!(row.children[0].bounds, (0.0, 0.0, 100.0, 50.0), "half as large");
    assert_eq!(row.children[1].bounds, (110.0, 0.0, 30.0, 30.0), "and the next one sits after it");
    let inner = &row.children[0].children;
    assert_eq!(inner[0].bounds, (50.0, 25.0, 50.0, 25.0), "what it holds, with it");
    assert!(matches!(&inner[0].items[0], Item::Rect { radius, stroke: Some(st), .. } if *radius == [5.0; 4] && st.width == 2.0 && st.dash == Some((4.0, 2.0))), "{:?}", inner[0].items);
    assert!(matches!(&inner[1].items[0], Item::Text(t) if t.size == 20.0), "{:?}", inner[1].items);
    assert_eq!(p[0].root.children[1].bounds, (300.0, 200.0, 20.0, 20.0), "placed with at, from its corner");
    assert_eq!(p[1].root.children[0].bounds, (0.0, 0.0, 150.0, 150.0), "on a call, the element it makes");
    let (_, d) = pages("slide
  rect w 10 h 10 fill #000 scale 0
");
    assert!(d.iter().any(|x| x.message.contains("scale")), "{d:?}");
}

#[test]
fn a_stack_places_children_on_top_of_each_other() {
    let (p, d) = pages("deck page 800 400\nslide\n  stack grow 1\n    rect fill #000\n    rect w 100 h 100 fill #fff place bottom_right\n");
    assert!(d.is_empty(), "{d:?}");
    let r = rects(&p[0]);
    assert_eq!(r[1], (0.0, 0.0, 800.0, 400.0));
    assert_eq!(r[2], (700.0, 300.0, 100.0, 100.0));
}

fn only_text(p: &Page) -> &Node {
    fn find(n: &Node) -> Option<&Node> {
        if n.text.is_some() { Some(n) } else { n.children.iter().find_map(find) }
    }
    find(&p.root).expect("a text node")
}

fn words_of(line: &TextLine) -> Vec<&str> {
    line.pieces.iter().map(|p| p.text.as_str()).collect()
}

#[test]
fn a_text_node_keeps_its_paragraphs_its_lines_and_where_they_sit() {
    let (p, d) = pages("deck page 800 400\nslide\n  text \"One\\ntwo\" size 40 w 400 padding 10 20 align right color #112233\n  rect w 10 h 10 fill #000\n");
    assert!(d.is_empty(), "{d:?}");
    assert!(p[0].root.children[1].text.is_none(), "only a text has words");
    let node = only_text(&p[0]);
    let block = node.text.as_ref().expect("a text");
    let (x, y, w, h) = node.bounds;
    assert_eq!(block.padding, [10.0, 20.0, 10.0, 20.0]);
    assert_eq!(block.inner, (x + 20.0, y + 10.0, w - 40.0, h - 20.0));
    assert_eq!(block.align, TextAlign::Right);
    assert_eq!(block.paragraphs.len(), 2, "one paragraph for each hard break");
    let baselines: Vec<f32> = node.items.iter().filter_map(|i| if let Item::Text(t) = i { Some(t.baseline) } else { None }).collect();
    for (para, (word, base)) in block.paragraphs.iter().zip(["One", "two"].into_iter().zip(baselines)) {
        assert_eq!(para.len(), 1);
        assert_eq!((words_of(&para[0]), para[0].baseline, para[0].height), (vec![word], base, 50.0));
        let piece = &para[0].pieces[0];
        assert_eq!((piece.size, piece.color, piece.opacity, piece.underline, piece.strike), (40.0, [0x11, 0x22, 0x33, 255], 1.0, None, None));
    }
}

#[test]
fn a_wrapped_text_is_one_paragraph_of_lines_without_the_spaces_where_it_broke() {
    let (p, d) = pages("deck page 800 400\nslide\n  text \"alpha beta gamma delta\" size 40 w 250\n");
    assert!(d.is_empty(), "{d:?}");
    let block = only_text(&p[0]).text.as_ref().expect("a text");
    assert_eq!(block.paragraphs.len(), 1);
    let lines = &block.paragraphs[0];
    assert!(lines.len() >= 2, "{lines:?}");
    assert!(lines.iter().all(|l| l.pieces.iter().all(|p| p.text == p.text.trim_end())), "{lines:?}");
    let all: Vec<String> = lines.iter().map(|l| l.pieces.iter().map(|p| p.text.as_str()).collect::<String>()).collect();
    assert_eq!(all.join(" "), "alpha beta gamma delta");
    assert!(lines.windows(2).all(|w| w[1].baseline - w[0].baseline == 50.0), "one line below the other");
    let blank = &pages("slide\n  text \"a\\n\\nb\"\n").0[0];
    assert_eq!(only_text(blank).text.as_ref().expect("a text").paragraphs.len(), 3, "an empty line is a paragraph");
}

#[test]
fn the_slide_number_is_a_piece_of_its_own_and_the_count_is_not() {
    let (p, d) = pages("deck page 800 400\nslide\n  text \"x\"\nslide\n  text \"Page {slide_number} of {slide_count}\" size 40\n");
    assert!(d.is_empty(), "{d:?}");
    let line = &only_text(&p[1]).text.as_ref().expect("a text").paragraphs[0][0];
    assert_eq!(words_of(line), ["Page ", "2", " of 2"]);
    assert_eq!(line.pieces.iter().map(|p| p.slide_number).collect::<Vec<_>>(), [false, true, false]);
}

#[test]
fn a_piece_for_each_style_on_a_line() {
    let (p, d) = pages("deck page 1600 400\nslide\n  text \"Q3 rose \" size 40 tracking 0.1 color #102030\n    span \"61%\" weight bold underline\n    span \" on\" strike #FF0000 size 20 italic\n");
    assert!(d.is_empty(), "{d:?}");
    let line = &only_text(&p[0]).text.as_ref().expect("a text").paragraphs[0][0];
    assert_eq!(words_of(line), ["Q3 rose ", "61%", " on"], "a space between two pieces stays");
    let (a, b, c) = (&line.pieces[0], &line.pieces[1], &line.pieces[2]);
    assert_ne!(a.face, b.face, "bold is another face");
    assert_ne!(a.face, c.face, "and italic too");
    assert_eq!((a.tracking, a.underline, a.strike), (0.1, None, None));
    assert_eq!((b.underline, b.strike), (Some([0x10, 0x20, 0x30, 255]), None), "the underline takes the text colour");
    assert_eq!((c.size, c.strike, c.underline), (20.0, Some([255, 0, 0, 255]), None));
}

#[test]
fn a_shadow_says_what_it_is_and_how_many_shapes_stand_for_it() {
    let (p, d) = pages("deck page 800 400\nslide\n  rect w 100 h 100 fill #FFFFFF shadow 20 8 #00000080 opacity 0.5\n  ellipse w 100 h 100 fill #FFFFFF shadow 20\n  rect w 10 h 10 fill #000\n");
    assert!(d.is_empty(), "{d:?}");
    let rect = &p[0].root.children[0];
    assert_eq!(rect.shadow, Some(ShadowInfo { blur: 20.0, dy: 8.0, color: [0, 0, 0, 128], opacity: 0.5, layers: 16 }));
    assert_eq!(rect.items.len(), 17, "the layers, then the rect");
    assert!(matches!(rect.items[16], Item::Rect { fill: Some(Paint::Solid([255, 255, 255, 255])), .. }));
    let ellipse = &p[0].root.children[1];
    assert_eq!(ellipse.shadow.as_ref().map(|s| s.layers), Some(16));
    assert!(matches!(ellipse.items[16], Item::Ellipse { .. }));
    assert!(p[0].root.children[2].shadow.is_none());
}

#[test]
fn a_list_and_a_table_keep_what_the_pages_do_not_show() {
    let (p, d) = pages("deck page 800 600\nslide\n  list gap 30 12 size 30 marker number #FF0000\n    text \"a\"\n    text \"b\"\n  list color #006600\n    text \"c\"\n  list marker none\n    text \"d\"\n  table [1, 2] w 600\n    row\n      text \"x\" padding 10\n      text \"y\" padding 10\n    row\n      text \"z\" padding 10\n      text \"t\" padding 10\n");
    assert!(d.is_empty(), "{d:?}");
    let kids = &p[0].root.children;
    assert_eq!(kids[0].list, Some(ListInfo { marker: Marker::Number, color: [255, 0, 0, 255], gap: (30.0, 12.0) }));
    assert_eq!(kids[1].list.as_ref().map(|l| (l.marker.clone(), l.color)), Some((Marker::Text(String::from("•")), [0, 0x66, 0, 255])));
    assert_eq!(kids[2].list.as_ref().map(|l| l.marker.clone()), Some(Marker::None));
    assert!(kids[0].children[0].list.is_none() && kids[3].list.is_none());
    let table = &kids[3];
    let columns = &table.table.as_ref().expect("a table").columns;
    let x = table.bounds.0;
    assert_eq!(columns, &[(x, 200.0), (x + 200.0, 400.0)]);
    let first = &table.children[0].children;
    assert_eq!((first[0].bounds.0, first[0].bounds.2, first[1].bounds.0, first[1].bounds.2), (x, 200.0, x + 200.0, 400.0), "the cells sit in the columns");
}

#[test]
fn what_a_node_adds_is_scaled_with_it() {
    let (p, d) = pages("deck page 800 400\nslide\n  stack at 100 50 w 400 h 200 scale 0.5 shadow 20 10\n    text \"Hi\" size 40 padding 10 20\n    table [1, 3] w 400 h 100 place bottom\n      row\n        text \"a\"\n        text \"b\"\n    list gap 8 6\n      text \"c\"\n");
    assert!(d.is_empty(), "{d:?}");
    let stack = &p[0].root.children[0];
    assert_eq!(stack.shadow.as_ref().map(|s| (s.blur, s.dy)), Some((10.0, 5.0)));
    let text = &stack.children[0];
    let block = text.text.as_ref().expect("a text");
    assert_eq!(block.padding, [5.0, 10.0, 5.0, 10.0]);
    let (x, y, w, h) = text.bounds;
    assert_eq!(block.inner, (x + 10.0, y + 5.0, w - 20.0, h - 10.0));
    let line = &block.paragraphs[0][0];
    assert_eq!((line.height, line.pieces[0].size), (25.0, 20.0));
    let base = text.items.iter().find_map(|i| if let Item::Text(t) = i { Some(t.baseline) } else { None }).expect("the text");
    assert_eq!(line.baseline, base, "the same baseline as the glyphs");
    let table = &stack.children[1];
    let columns = &table.table.as_ref().expect("a table").columns;
    assert_eq!(columns, &[(table.bounds.0, 50.0), (table.bounds.0 + 50.0, 150.0)]);
    assert_eq!(stack.children[2].list.as_ref().map(|l| l.gap), Some((4.0, 3.0)));
}

#[test]
fn the_deck_line_is_kept_for_the_theme() {
    let mut fonts = FontSet::new();
    let none = HashMap::<String, String>::new();
    let c = crate::compile("deck fill #F6F4EF accent #E8590C font \"Archivo\" size 32 color #14161B\nslide\n", &none, &mut fonts);
    assert_eq!(c.deck, crate::DeckInfo { font: String::from("Archivo"), color: [0x14, 0x16, 0x1B, 255], fill: Paint::Solid([0xF6, 0xF4, 0xEF, 255]), accent: [0xE8, 0x59, 0x0C, 255] });
    let c = crate::compile("slide\n", &none, &mut fonts);
    assert_eq!((c.deck.font.as_str(), c.deck.color, c.deck.fill), ("Inter", [17, 17, 17, 255], Paint::Solid([255, 255, 255, 255])));
}
