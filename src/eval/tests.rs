use super::*;
use super::expr::read_csv;
use crate::syntax::parse;

fn parsed(src: &str) -> Vec<Stmt> {
    let (stmts, d) = parse(src);
    assert!(d.is_empty(), "{d:?}");
    stmts
}

fn run(src: &str) -> (Deck, Vec<Diagnostic>) {
    let files: HashMap<String, Vec<u8>> = HashMap::from([("s.csv".to_string(), b"q,v\nQ1,10\nQ2,30\n".to_vec()), ("wide.png".to_string(), include_bytes!("../testdata/wide.png").to_vec())]);
    evaluate(&parsed(src), &files, &["Inter".to_string()])
}

fn texts(e: &Element, out: &mut Vec<String>) {
    if let Kind::Text { spans, .. } = &e.kind {
        out.push(spans.iter().map(|s| s.text.as_str()).collect());
    }
    e.children.iter().for_each(|c| texts(c, out));
}

#[test]
fn loops_over_a_table_with_interpolation() {
    let (deck, d) = run("let s = table\n  q v\n  \"Q1\" 10\n  \"Q2\" 30\nslide\n  for r in s\n    text \"{r.q}: {r.v * 2}\"\n");
    assert!(d.is_empty(), "{d:?}");
    let mut t = Vec::new();
    texts(&deck.slides[0], &mut t);
    assert_eq!(t, ["Q1: 20", "Q2: 60"]);
}

#[test]
fn csv_and_column_access() {
    let (deck, d) = run("let s = csv(\"s.csv\")\nslide\n  text \"{max(s.v)} {len(s)}\"\n");
    assert!(d.is_empty(), "{d:?}");
    let mut t = Vec::new();
    texts(&deck.slides[0], &mut t);
    assert_eq!(t, ["30 2"]);
}

#[test]
fn definitions_take_values_and_properties() {
    let (deck, d) = run("def kpi(v, label = \"x\")\n  column\n    text v size 80\n    text label\nslide\n  kpi \"18%\" \"growth\" grow 1\n");
    assert!(d.is_empty(), "{d:?}");
    let col = &deck.slides[0].children[0];
    assert_eq!(col.style.grow, Some(1.0));
    assert!(matches!(&col.children[0].kind, Kind::Text { spans, .. } if spans[0].style.size == 80.0));
}

#[test]
fn text_style_is_inherited_and_markup_splits_spans() {
    let (deck, d) = run("deck accent #FF0000\nslide color #00FF00 size 50\n  text \"a *b* **c**\"\n");
    assert!(d.is_empty(), "{d:?}");
    let Kind::Text { spans, .. } = &deck.slides[0].children[0].kind else { panic!() };
    assert_eq!(spans.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["a ", "b", " ", "c"]);
    assert_eq!(spans[0].style.color, [0, 255, 0, 255]);
    assert_eq!(spans[1].style.color, [255, 0, 0, 255]);
    assert_eq!(spans[3].style.weight, 700);
    assert_eq!(spans[0].style.size, 50.0);
}

#[test]
fn a_broken_slide_does_not_stop_the_others() {
    let (deck, d) = run("slide\n  text \"ok\"\nslide\n  text missing\nslide\n  txt \"x\"\nslide\n  text \"ok\"\n");
    assert_eq!(deck.slides.len(), 2);
    assert_eq!(d.iter().map(|x| x.line).collect::<Vec<_>>(), [4, 6]);
    assert!(d[0].message.contains("`missing` is not defined"), "{}", d[0].message);
    assert!(d[1].message.contains("did you mean `text`"), "{}", d[1].message);
}

#[test]
fn unknown_font_lists_the_available_ones() {
    let (_, d) = run("slide\n  text \"a\" font \"Comic\"\n");
    assert!(d[0].message.contains("\"Inter\""), "{}", d[0].message);
}

#[test]
fn true_and_false_in_a_table_are_booleans() {
    let (deck, d) = run("let t = table\n  name best\n  \"a\" false\n  \"b\" true\nslide\n  for r in t\n    if r.best\n      text r.name\n");
    assert!(d.is_empty(), "{d:?}");
    let mut t = Vec::new();
    texts(&deck.slides[0], &mut t);
    assert_eq!(t, ["b"]);
}

#[test]
fn a_library_brings_its_definitions_and_content_takes_the_lines_under_a_call() {
    let files: HashMap<String, String> = HashMap::from([
        ("brand.tela".to_string(), "deck accent #00FF00\nlet ink = #112233\ndef card(title)\n  column fill #fff\n    text title\n    content\n".to_string()),
    ]);
    let src = "use \"brand.tela\"\nslide\n  for n in [1, 2]\n    card \"T{n}\"\n      text \"body {n}\" color ink\n";
    let (deck, d) = evaluate(&parsed(src), &files, &["Inter".to_string()]);
    assert!(d.is_empty(), "{d:?}");
    let mut t = Vec::new();
    texts(&deck.slides[0], &mut t);
    assert_eq!(t, ["T1", "body 1", "T2", "body 2"]);
    assert_eq!(deck.accent, [0, 255, 0, 255]);
}

#[test]
fn a_broken_line_in_a_library_is_reported_on_the_use_and_the_rest_still_loads() {
    let files: HashMap<String, String> = HashMap::from([("lib.tela".to_string(), "let ink = #112233\nlet = 3\ndef box()\n  rect fill ink\n".to_string())]);
    let (deck, d) = evaluate(&parsed("use \"lib.tela\"\nslide\n  box\n"), &files, &["Inter".to_string()]);
    assert!(d.len() == 1 && d[0].line == 1 && d[0].message.contains("\"lib.tela\", line 2"), "{d:?}");
    assert_eq!(deck.slides[0].children.len(), 1);
}

#[test]
fn a_library_that_uses_itself_is_refused() {
    let files: HashMap<String, String> = HashMap::from([("a.tela".to_string(), "use \"a.tela\"\n".to_string())]);
    let (_, d) = evaluate(&parsed("use \"a.tela\"\n"), &files, &["Inter".to_string()]);
    assert!(d[0].message.contains("uses itself"), "{d:?}");
}

#[test]
fn sin_and_cos_turn_like_an_arc_and_mod_is_never_negative() {
    let (deck, d) = run("slide\n  text \"{round(sin(90), 6)} {round(cos(180), 6)} {round(sin(30), 6)} {mod(7, 3)} {mod(-1, 3)} {mod(5.5, 2)}\"\n");
    assert!(d.is_empty(), "{d:?}");
    let mut out = Vec::new();
    texts(&deck.slides[0], &mut out);
    assert_eq!(out, ["1 -1 0.5 1 2 1.5"]);
    let (_, d) = run("slide\n  text \"{mod(1, 0)}\"\n");
    assert!(d[0].message.contains("by 0"), "{d:?}");
}

#[test]
fn a_csv_cell_is_a_number_only_when_written_as_one() {
    let Ok(Value::List(rows)) = read_csv("zip,a,b,c,d,e
00123,1.5,-2,NaN,1e3,0
") else { panic!() };
    let Value::Record(cells) = &rows[0] else { panic!() };
    let got: Vec<&Value> = cells.iter().map(|(_, v)| v).collect();
    assert_eq!(got, [&Value::Str("00123".into()), &Value::Num(1.5), &Value::Num(-2.0), &Value::Str("NaN".into()), &Value::Str("1e3".into()), &Value::Num(0.0)]);
}

#[test]
fn numbers_stay_finite_and_columns_stay_few() {
    let big = format!("1{}", "0".repeat(300));
    let (_, d) = run(&format!("let big = {big}\nslide\n  rect w (big * big) h 10 fill #000\n"));
    assert!(d.len() == 1 && d[0].message.contains("too large"), "{d:?}");
    let (_, d) = crate::syntax::parse(&format!("slide\n  rect w {big}{big} h 10 fill #000\n"));
    assert!(d.len() == 1 && d[0].message.contains("too large"), "{d:?}");
    for src in ["slide\n  table 100000000000\n    row\n      text \"a\"\n", "slide\n  grid 1000\n    rect\n"] {
        let (_, d) = run(src);
        assert!(d.len() == 1 && d[0].message.contains("at most 100 columns"), "{d:?}");
    }
}

#[test]
fn else_if_chains_and_stroke_none_takes_the_outline_off() {
    let (deck, d) = run("slide\n  for n in [1, 2, 3]\n    if n == 1\n      text \"one\"\n    else if n == 2\n      text \"two\"\n    else\n      text \"many\"\n");
    assert!(d.is_empty(), "{d:?}");
    let mut out = Vec::new();
    texts(&deck.slides[0], &mut out);
    assert_eq!(out, ["one", "two", "many"]);
    let (deck, d) = run("def box()\n  rect w 10 h 10 fill #000 stroke #F00 3\nslide\n  box stroke none\n  rect w 10 h 10 fill #000 stroke if(false, #F00, none)\n");
    assert!(d.is_empty(), "{d:?}");
    assert!(deck.slides[0].children.iter().all(|r| r.style.stroke.is_none()));
}

#[test]
fn slides_know_their_number_and_the_count() {
    let (deck, d) = run("def footer()\n  text \"{slide_number} / {slide_count}\"\nslide\n  footer\nfor i in range(2)\n  slide\n    footer\n");
    assert!(d.is_empty(), "{d:?}");
    let got: Vec<String> = deck.slides.iter().map(|s| { let mut o = Vec::new(); texts(s, &mut o); o.join("") }).collect();
    assert_eq!(got, ["1 / 3", "2 / 3", "3 / 3"]);
    let (_, d) = run("let n = slide_number\nslide\n  text \"x\"\n");
    assert!(d[0].message.contains("inside a slide"), "{d:?}");
}

#[test]
fn fmt_groups_thousands_with_the_marks_given() {
    let (deck, d) = run(r#"slide
  text "{fmt(1234567.891, 2, ",")}|{fmt(1234.5, 1, ".", ",")}|{fmt(-1234, 0, " ")}|{fmt(999, 0, ",")}|{fmt(12400)}"
"#);
    assert!(d.is_empty(), "{d:?}");
    let mut out = Vec::new();
    texts(&deck.slides[0], &mut out);
    assert_eq!(out, ["1,234,567.89|1.234,5|-1 234|999|12400"]);
}

#[test]
fn a_definition_makes_slides_and_an_unknown_name_says_so() {
    let (deck, d) = run("def section(title)
  slide padding 100
    text title
    content
section \"One\"
  text \"body\"
section \"Two\"
");
    assert!(d.is_empty() && deck.slides.len() == 2, "{d:?}");
    let (_, d) = run("def section(title)
  slide
    text title
sectoin \"One\"
");
    assert!(d.len() == 1 && d[0].message.contains("did you mean `section`"), "{d:?}");
}

#[test]
fn calls_and_texts_say_what_went_wrong_or_just_work() {
    let def = "def bars(rows, bar = 10)\n  column\n    for r in rows\n      rect w 10 h bar fill #000\n";
    let (deck, d) = run(&format!("{def}slide\n  bars [1, 2] h 600 bar 80\n"));
    assert!(d.is_empty(), "a named value may follow the properties: {d:?}");
    assert_eq!(deck.slides[0].children[0].children[0].style.h, Some(Dim::Px(80.0)));
    let (deck, d) = run("def footer\n  text \"x\"\nslide\n  footer()\n");
    assert!(d.is_empty() && deck.slides[0].children.len() == 1, "a definition without values, with or without parentheses: {d:?}");
    let (_, d) = crate::syntax::parse("slide\n  poly place middle [[0, 0], [1, 1]]\n");
    assert!(d.len() == 1 && d[0].message.contains("before its properties"), "{d:?}");
    let (deck, d) = run("slide\n  text \"\"\n  text \"a\"\n");
    assert!(d.is_empty() && deck.slides[0].children.len() == 1, "an empty text draws nothing: {d:?}");
    let (deck, d) = run("slide\n  text \"5 * 3\"\n");
    let mut t = Vec::new();
    texts(&deck.slides[0], &mut t);
    assert!(d.is_empty() && t == ["5 * 3"], "a lone star is a star: {t:?}");
    let (_, d) = run("def num(r, v)\n  text \"{v}\"\nslide\n  for r in [1]\n    num r r\n");
    assert!(d.len() == 1 && d[0].message.contains("write (r)"), "{d:?}");
    let (_, d) = run("slide\n  rect w 10 h 10 fill #000 radius (\"\" + \"\")\n");
    assert!(d.len() == 1 && !d[0].message.contains("a number must be a number") && d[0].message.contains("\"\""), "{d:?}");
    let (_, d) = run("slide\n  table [1, 1]\n    text \"a\"\n");
    assert!(d.len() == 1 && d[0].message.contains("inside a row"), "{d:?}");
}

#[test]
fn cumsum_gives_running_totals() {
    let (deck, d) = run(r#"slide
  text "{join(cumsum([58, 17, 14, 11]), " ")}"
"#);
    assert!(d.is_empty(), "{d:?}");
    let mut t = Vec::new();
    texts(&deck.slides[0], &mut t);
    assert_eq!(t, ["58 75 89 100"]);
}

#[test]
fn the_accent_is_a_value_on_an_element_line() {
    let (deck, d) = run("deck accent #123456
slide
  rect w 10 h 10 fill accent
  text slide_number
");
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(deck.slides[0].children[0].style.fill, Some(Paint::Solid([0x12, 0x34, 0x56, 255])));
}

#[test]
fn if_computes_only_the_branch_it_takes() {
    let (deck, d) = run("let xs = []
slide
  text if(len(xs) > 0, xs[0], \"empty\")
");
    assert!(d.is_empty(), "{d:?}");
    let mut out = Vec::new();
    texts(&deck.slides[0], &mut out);
    assert_eq!(out, ["empty"]);
}

#[test]
fn none_can_be_chosen_in_an_expression() {
    let (deck, d) = run("slide
  for on in [true, false]
    rect fill if(on, #FF0000, none) stroke #000000
");
    assert!(d.is_empty(), "{d:?}");
    let fills: Vec<bool> = deck.slides[0].children.iter().map(|r| r.style.fill.is_some()).collect();
    assert_eq!(fills, [true, false]);
}

#[test]
fn a_plot_turns_data_into_places() {
    let (deck, d) = run("slide\n  plot w 1000 h 500 xrange 0 10 yrange 0 100\n    poly zip([0, 10], [0, 100])\n    ellipse at 5 25 w 10 h 10\n    text \"label\" at 10 0\n");
    assert!(d.is_empty(), "{d:?}");
    let plot = &deck.slides[0].children[0];
    assert!(matches!(&plot.children[0].kind, Kind::Poly { points, .. } if points == &[(0.0, 1.0), (1.0, 0.0)]));
    assert_eq!(plot.children[1].style.anchor, Some((0.5, 0.75)));
    assert_eq!(plot.children[2].style.anchor, Some((1.0, 1.0)), "a text goes on its point too");
}

#[test]
fn alignment_words_are_checked_against_the_direction() {
    let (_, d) = run("slide\n  row align stretch\n    rect\n");
    assert!(d[0].message.contains("grow"), "{d:?}");
    let (_, d) = run("slide\n  column\n    rect place top\n");
    assert!(d[0].message.contains("sideways"), "{d:?}");
    let (_, d) = run("slide\n  text \"a\" gap 10\n");
    assert!(d[0].message.contains("does not apply to text"), "{d:?}");
}

/// A sample value for each property that is not inherited text style, and an element it fits.
fn sample(name: &str) -> (&'static str, &'static str) {
    match name {
        "w" | "h" | "min_w" | "max_w" | "min_h" | "max_h" => ("rect", "40"),
        "grow" | "shrink" | "ratio" | "radius" | "rotate" | "scale" => ("rect", "2"),
        "padding" => ("rect", "1 2 3 4"),
        "at" => ("rect", "10 20"),
        "place" => ("rect", "bottom_right"),
        "gap" => ("column", "10 20"),
        "align" => ("text \"a\"", "center"),
        "valign" => ("column", "bottom"),
        "flow" => ("grid 2", "down"),
        "fill" | "stroke" => ("rect", "#123456"),
        "dash" => ("line", "8 6"),
        "opacity" => ("rect", "0.5"),
        "shadow" => ("rect", "20 4 #00000040"),
        "clip" | "smooth" | "closed" | "area" => (if name == "clip" { "column" } else { "poly [[0, 0], [1, 1]]" }, ""),
        "from" | "to" | "thick" => ("arc", "30"),
        "fit" => ("image \"wide.png\"", "contain"),
        "marker" => ("list", "number #FF0000"),
        "xrange" | "yrange" => ("plot", "0 10"),
        _ => panic!("no sample for `{name}`: add one"),
    }
}

#[test]
fn every_property_written_on_a_call_works_as_on_the_element() {
    for p in props::PROPS.iter().filter(|p| !matches!(p.group, Group::Text | Group::Deck)) {
        let (el, vals) = sample(p.name);
        let (direct, d) = run(&format!("slide\n  stack\n    {el} {} {vals}\n", p.name));
        assert!(d.is_empty(), "{}: {d:?}", p.name);
        let (called, d) = run(&format!("def d()\n  {el}\nslide\n  stack\n    d {} {vals}\n", p.name));
        if p.group == Group::Plot {
            assert!(d[0].message.contains("as values"), "{}: {d:?}", p.name);
            continue;
        }
        assert!(d.is_empty(), "{}: {d:?}", p.name);
        let (a, b) = (&direct.slides[0].children[0].children[0], &called.slides[0].children[0].children[0]);
        assert_eq!((&a.kind, &a.style), (&b.kind, &b.style), "{}", p.name);
    }
}

#[test]
fn at_on_a_call_inside_a_plot_is_a_data_point() {
    let (deck, d) = run("def dot()\n  ellipse w 10 h 10\nslide\n  plot xrange 0 10 yrange 0 100\n    dot at 5 25\n");
    assert!(d.is_empty(), "{d:?}");
    let dot = &deck.slides[0].children[0].children[0];
    assert_eq!((dot.style.anchor, dot.style.at), (Some((0.5, 0.75)), None));
}

#[test]
fn a_slide_nested_too_deep_does_not_lower_the_limit_for_the_next() {
    let nested = |n: usize| (1..n).map(|i| format!("{}column\n", "  ".repeat(i))).collect::<String>();
    let deepest = (1..MAX_DEPTH + 5).take_while(|&n| run(&format!("slide\n{}", nested(n))).1.is_empty()).last().unwrap();
    let (_, d) = run(&format!("slide\n{}slide\n{}", nested(deepest + 1), nested(deepest)));
    assert_eq!(d.len(), 1, "{d:?}");
}

#[test]
fn a_let_in_a_loop_cannot_change_a_variable_from_outside_it() {
    let (_, mut d) = run("let total = 0\nslide\n  for v in [1, 2]\n    let total = total + v\n    text \"{total}\"\n");
    d.dedup();
    assert!(d.len() == 1 && d[0].line == 4 && d[0].message.contains("sum("), "{d:?}");
    let (_, d) = run("slide\n  for v in [1, 2]\n    let half = v / 2\n    text \"{half}\"\n");
    assert!(d.is_empty(), "a new name in a loop: {d:?}");
    let (_, d) = run("def tag(n)\n  let tens = n * 10\n  text \"{tens}\"\nslide\n  let tens = 5\n  for n in [1, 2]\n    tag n\n");
    assert!(d.is_empty(), "a definition's own names are its own: {d:?}");
}

#[test]
fn a_definition_sees_its_values_and_the_decks_variables_not_the_callers() {
    let (_, d) = run("def tag()\n  text \"{n}\"\nslide\n  for n in [1]\n    tag\n");
    assert!(d.len() == 1 && d[0].message.contains("give it as a value"), "{d:?}");
    let (_, d) = run("def tag()\n  text \"{x}\"\nslide\n  let x = 1\n  tag\n");
    assert!(d.len() == 1 && d[0].message.contains("give it as a value"), "{d:?}");
    let (deck, d) = run("let ink = #112233\ndef tag(n)\n  let twice = n * 2\n  text \"{twice}\" color ink\nslide\n  for n in [1]\n    tag n\n");
    assert!(d.is_empty(), "{d:?}");
    let mut t = Vec::new();
    texts(&deck.slides[0], &mut t);
    assert_eq!(t, ["2"]);
}

#[test]
fn an_error_in_the_lines_under_a_library_call_stays_on_its_own_line() {
    let files: HashMap<String, String> = HashMap::from([("lib.tela".to_string(), "def inner()\n  stack\n    content\ndef card()\n  column\n    inner\n      content\n".to_string())]);
    let (_, d) = evaluate(&parsed("use \"lib.tela\"\nslide\n  card\n    text missing\n"), &files, &["Inter".to_string()]);
    assert!(d.len() == 1 && d[0].line == 4 && d[0].message.starts_with("`missing`"), "{d:?}");
    let files: HashMap<String, String> = HashMap::from([("lib.tela".to_string(), "def inner()\n  stack\n    content\ndef card()\n  column\n    inner\n      text missing\n".to_string())]);
    let (_, d) = evaluate(&parsed("use \"lib.tela\"\nslide\n  card\n"), &files, &["Inter".to_string()]);
    assert!(d.len() == 1 && d[0].line == 3 && d[0].message.starts_with("in \"lib.tela\", line 7: `missing`"), "{d:?}");
}

#[test]
fn an_image_is_read_from_the_decks_folder_with_its_size() {
    let files: HashMap<String, Vec<u8>> = HashMap::from([("wide.png".to_string(), include_bytes!("../testdata/wide.png").to_vec()), ("notes.txt".to_string(), b"hello".to_vec())]);
    let ev = |src: &str| evaluate(&parsed(src), &files, &["Inter".to_string()]);
    let (deck, d) = ev("slide
  image \"wide.png\"
  image \"wide.png\" fit contain
");
    assert!(d.is_empty(), "{d:?}");
    let kinds: Vec<_> = deck.slides[0].children.iter().map(|c| match &c.kind {
        Kind::Image { size, cover, .. } => (*size, *cover),
        k => panic!("{k:?}"),
    }).collect();
    assert_eq!(kinds, [((4, 2), true), ((4, 2), false)]);
    let (_, d) = ev("slide
  image \"missing.png\"
  image \"notes.txt\"
");
    assert!(d.len() == 2 && d[0].message.contains("no file \"missing.png\"") && d[1].message.contains("PNG, JPEG or WebP"), "a broken line leaves out its slide, and the other lines are still looked through: {d:?}");
    let (_, d) = ev("slide
  image \"notes.txt\"
");
    assert!(d.len() == 1 && d[0].message.contains("PNG, JPEG or WebP"), "{d:?}");
}

#[test]
fn values_on_a_call_can_be_named() {
    let def = "def kpi(value, label = \"x\", delta = \"-\")\n  column\n    text value\n    text label\n    text delta\n";
    let said = |call: &str| {
        let (deck, d) = run(&format!("{def}let label = \"L\"\nlet big = \"B\"\nslide\n  {call}\n"));
        assert!(d.is_empty(), "{call}: {d:?}");
        let mut t = Vec::new();
        texts(&deck.slides[0], &mut t);
        t
    };
    assert_eq!(said("kpi delta \"+3\" value \"4.8M\""), ["4.8M", "x", "+3"]);
    assert_eq!(said("kpi \"4.8M\" delta \"+3\""), ["4.8M", "x", "+3"], "the others fill the rest in order");
    assert_eq!(said("kpi \"v\" (label)"), ["v", "L", "-"], "a variable named like a value goes in parentheses");
    assert_eq!(said("kpi \"v\" label"), ["v", "L", "-"], "a bare name with nothing after it is a variable");
    assert_eq!(said("kpi big \"note\""), ["B", "note", "-"], "a name that is not a value of the definition is a variable");
    let (_, d) = run(&format!("{def}slide\n  kpi valeu \"4.8M\"\n"));
    assert!(d.len() == 1 && d[0].message.contains("did you mean `value`"), "{d:?}");
    let (_, d) = run(&format!("{def}slide\n  kpi value \"a\" value \"b\"\n"));
    assert!(d.len() == 1 && d[0].message.contains("twice"), "{d:?}");
    let (_, d) = crate::syntax::parse("def box(w)\n  rect\n");
    assert!(d.len() == 1 && d[0].message.contains("property"), "{d:?}");
}

#[test]
fn runaway_loops_stop() {
    let (_, d) = run("slide\n  for i in range(1000000)\n    rect\n");
    assert!(!d.is_empty());
}

fn run_source(src: &str) -> (Deck, Vec<Diagnostic>) {
    let (stmts, mut d) = parse(src);
    let (deck, e) = evaluate(&stmts, &HashMap::<String, Vec<u8>>::new(), &["Inter".to_string()]);
    d.extend(e);
    d.sort_by_key(|x| x.line);
    (deck, d)
}

#[test]
fn a_slide_with_an_error_in_any_line_is_left_out_and_every_line_of_it_is_looked_through() {
    let (deck, d) = run_source("slide\n  text \"{slide_number}\"\nslide\n  text \"a\" sizee 4\n  text \"b\" color nope\nslide\n  text \"{slide_number}\"\n");
    assert_eq!(d.iter().map(|x| x.line).collect::<Vec<_>>(), [4, 5], "{d:?}");
    assert_eq!(deck.failed, [(1, 3)], "the slide keeps its place");
    let mut t = Vec::new();
    deck.slides.iter().for_each(|s| texts(s, &mut t));
    assert_eq!(t, ["1", "2"], "the slide left out takes no number");
}

#[test]
fn a_loop_of_slides_keeps_those_before_the_first_error_and_still_reports_the_later_ones() {
    let (deck, mut d) = run_source("let rows = [1, 2, 3, 4]\nfor r in rows\n  slide\n    text \"{r}\" color (if(r == 2, nope, if(r == 4, nope2, #111111)))\n");
    d.dedup_by_key(|x| x.message.clone());
    assert_eq!(d.len(), 2, "{d:?}");
    assert_eq!(deck.slides.len(), 1, "what the loop makes after the error is not kept");
    assert_eq!(deck.failed, [(1, 2)]);
}

#[test]
fn a_call_that_keeps_failing_stops_at_the_limit_instead_of_trying_every_path() {
    let (_, d) = run_source("def r()\n  column\n    r\n    r\nslide\n  r\n");
    assert!(d.iter().any(|x| x.message.contains("too deep")) && d.len() < 10, "{d:?}");
}

#[test]
fn a_typeface_given_as_a_weight_is_sent_to_font() {
    let (_, d) = run("slide\n  text \"a\" weight \"Inter\"\n");
    assert_eq!(d[0].message, "`Inter` is not a weight: regular, medium, semibold, bold, extrabold, black, or 100 to 900; a typeface goes in `font`: font \"Inter\"");
    let (_, d) = run("slide\n  text \"a\" weight heavy\n");
    assert_eq!(d[0].message, "`heavy` is not a weight: regular, medium, semibold, bold, extrabold, black, or 100 to 900");
}

#[test]
fn a_bullet_typed_into_a_list_item_is_a_second_bullet() {
    let (_, d) = run("slide\n  list\n    text \"• One\"\n    text \"- Two\"\n    text \"– Three\"\n    text \"* Four\"\n    text \"Five\"\n    text \"-5 degrees\"\n    text \"**Six** done\"\n");
    assert_eq!(d.iter().map(|x| (x.line, x.warning)).collect::<Vec<_>>(), [(3, true), (4, true), (5, true), (6, true)], "{d:?}");
    assert_eq!(d[0].message, "the list draws its own bullets: remove the \"•\" at the start of this text");
    let (_, d) = run("slide\n  list marker none\n    text \"• One\"\n  text \"• Two\"\n  column\n    text \"- Three\"\n");
    assert!(d.is_empty(), "no list marker, or no list: {d:?}");
    let (_, d) = run("def item(t)\n  text t\nslide\n  list\n    item \"• One\"\n");
    assert_eq!(d.iter().map(|x| x.line).collect::<Vec<_>>(), [2], "{d:?}");
    let (_, d) = run("def points()\n  list\n    text \"• One\"\nslide\n  points marker none\n");
    assert!(d.is_empty(), "the marker given on the call: {d:?}");
    let (_, d) = run("def points()\n  list marker none\n    text \"• One\"\nslide\n  points marker \"→\"\n");
    assert_eq!(d.iter().map(|x| x.line).collect::<Vec<_>>(), [3], "a marker given back on the call: {d:?}");
}

#[test]
fn a_slide_that_draws_its_number_twice_says_so_once_where_the_second_comes_from() {
    let src = "def footer()\n  text \"{slide_number} / {slide_count}\" size 20\ndef topic(title)\n  slide\n    text title\n    column\n      content\n    footer\ntopic \"Why\"\n  text \"a\"\n  footer\ntopic \"Next\"\n  text \"b\"\n";
    let (_, d) = run(src);
    assert_eq!(d.iter().map(|x| (x.line, x.warning)).collect::<Vec<_>>(), [(9, true)], "{d:?}");
    assert_eq!(d[0].message, "this slide draws its number twice, the second at line 8: keep one `{slide_number}`");
    let (_, d) = run("slide\n  text \"{slide_number}\"\n  row\n    text \"page {slide_number}\"\n    text \"{slide_number}\"\n");
    assert_eq!(d.iter().map(|x| (x.line, x.warning)).collect::<Vec<_>>(), [(1, true)], "once per slide: {d:?}");
    assert!(d[0].message.contains("at line 4"), "{d:?}");
    let (_, d) = run("slide\n  text \"{slide_number} {slide_count}\"\nslide\n  text \"{slide_number}\"\n  text \"a\"\n");
    assert!(d.is_empty(), "one number to a slide: {d:?}");
}

#[test]
fn the_same_value_twice_in_one_text_is_reported_on_the_source() {
    let data = "let p = {price: 14.8, unit: \"kg\", other: 14.8}\n";
    let (_, d) = run(&format!("{data}slide\n  text \"{{p.price}}\\n{{fmt(p.price, 2, \".\", \",\")}} {{p.unit}}\"\n"));
    assert_eq!(d.iter().map(|x| (x.line, x.warning)).collect::<Vec<_>>(), [(3, true)], "{d:?}");
    assert_eq!(d[0].message, "the same value, `p.price`, appears twice in this text: show it once");
    let (_, d) = run(&format!("{data}slide\n  text \"{{p.price}} {{p.other}}\"\n  text \"{{p.price + 1}} {{p.price}}\"\n  text \"{{min(p.price, 1)}} {{max(p.price, 1)}}\"\n  text \"{{p.price}}\"\n    span \"{{p.unit}}\"\n"));
    assert!(d.is_empty(), "equal numbers, or different values of one field, are not the same value: {d:?}");
    let (_, d) = run("let xs = [1, 2]\nslide\n  text \"{xs[0]} {xs[1]}\"\n  text \"{xs[0]} {fmt(xs[0], 1)}\"\n");
    assert_eq!(d.iter().map(|x| (x.line, x.warning)).collect::<Vec<_>>(), [(4, true)], "{d:?}");
}

#[test]
fn a_line_indented_under_a_text_is_said_to_be_read_as_part_of_it() {
    let (_, d) = run("slide\n  text \"Hello\"\n    text \"World\"\n");
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].message, "this `text` is indented under the text on line 2, so it is read as part of it, and only `span` lines go inside a text: put it at the same indentation as that text");
    let (_, d) = run("slide\n  text \"Hello\"\n    for i in range(2)\n      span \"x\"\n");
    assert_eq!(d[0].message, "this line is indented under the text on line 2, so it is read as part of it, and only `span` lines go inside a text: put it at the same indentation as that text");
}

#[test]
fn size_on_a_shape_says_shapes_take_w_and_h() {
    let (_, d) = run("slide\n  ellipse size 120\n");
    assert_eq!(d[0].message, "`size` is a font size and does nothing on an ellipse: a shape takes `w` and `h`, as `ellipse w 120 h 120`");
    assert!(d[0].warning, "{d:?}");
    let (_, d) = run("slide\n  row size 20\n    text \"a\"\n");
    assert!(d.is_empty(), "a container passes its size on to the text inside: {d:?}");
}

#[test]
fn use_of_a_data_file_says_how_data_is_read() {
    let (_, d) = run("use \"s.csv\"\nslide\n  text \"a\"\n");
    assert_eq!(d[0].message, "\"s.csv\" is data, not a library: read it with `let rows = csv(\"s.csv\")`, and `use` takes .tela libraries and .ttf or .otf fonts");
    let (_, d) = run("use \"wide.png\"\nslide\n  text \"a\"\n");
    assert_eq!(d[0].message, "\"wide.png\" is a picture, not a library: show it with `image \"wide.png\"`, and `use` takes .tela libraries and .ttf or .otf fonts");
}

#[test]
fn a_call_of_a_name_that_is_not_a_definition_hints_at_a_rename() {
    let (_, d) = run("def paint(t)\n  text t\nslide\n  fill \"a\"\nfill \"b\"\n");
    assert_eq!(d[0].message, "`fill` is a property, so no definition is called that; this deck's definitions are `paint`: if one was renamed, call it by its new name");
    assert_eq!(d[1].message, d[0].message);
    let (_, d) = run("def paint(t)\n  text t\nslide\n  banner \"a\"\nink \"b\"\n");
    assert!(d[0].message.contains("`banner` is not an element") && d[0].message.contains("if one was renamed"), "{d:?}");
}
