use super::*;

#[test]
fn a_file_saved_with_a_byte_order_mark_reads_as_without_it() {
    let plain = "slide\n  text \"€ 1,061\" size 40\n";
    let (with, d) = parse(&format!("\u{feff}{plain}"));
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(format!("{with:?}"), format!("{:?}", parse(plain).0));
}

#[test]
fn a_property_name_touching_its_parenthesis_is_the_function() {
    let (stmts, d) = parse("slide
  text upper(q) size 40 upper
");
    assert!(d.is_empty(), "{d:?}");
    let Stmt::Elem { children, .. } = &stmts[0] else { panic!() };
    let Stmt::Elem { args, props, .. } = &children[0] else { panic!() };
    assert!(matches!(&args[0].value, Expr::Call(f, _) if f == "upper"), "{args:?}");
    assert_eq!(props.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["size", "upper"]);
}

#[test]
fn a_name_that_is_a_property_is_refused_where_it_is_given() {
    for (src, line) in [
        ("let size = 3
", 1),
        ("let w = table
  a
  1
", 1),
        ("slide
  for i, w in [1]
    text \"x\"
", 2),
        ("slide
  for h in [1]
    text \"x\"
", 2),
        ("def card(t, h = 4)
  text t
", 1),
        ("def flow()
  text \"x\"
", 1),
        ("def text()
  rect
", 1),
    ] {
        let (_, d) = parse(src);
        assert!(d.len() == 1 && d[0].line == line && d[0].message.contains("cannot be called"), "{src}: {d:?}");
    }
}

#[test]
fn a_property_that_still_needs_a_value_takes_the_name_after_it() {
    let (stmts, d) = parse("slide
  rect w 10 h 10 fill accent radius 4
");
    assert!(d.is_empty(), "{d:?}");
    let Stmt::Elem { children, .. } = &stmts[0] else { panic!() };
    let Stmt::Elem { props, .. } = &children[0] else { panic!() };
    assert_eq!(props.iter().map(|p| (p.key.as_str(), p.values.len())).collect::<Vec<_>>(), [("w", 1), ("h", 1), ("fill", 1), ("radius", 1)]);
}

#[test]
fn nesting_too_deep_is_an_error_not_a_crash() {
    let deep = |open: &str, close: &str| format!("slide\n  text \"{{{}1{}}}\"\n", open.repeat(20_000), close.repeat(20_000));
    let texts = (0..5_000).fold(String::from("1"), |inner, _| format!("\"{{{inner}}}\""));
    for src in [
        deep("(", ")"),
        deep("[", "]"),
        format!("slide\n  text ({}1)\n", "-".repeat(20_000)),
        format!("slide\n  text ({}true)\n", "not ".repeat(20_000)),
        format!("slide\n  text {texts}\n"),
        (0..5_000).map(|i| format!("{}column\n", " ".repeat(i))).collect(),
    ] {
        let (_, d) = parse(&src);
        assert!(d.iter().any(|d| d.message.contains("deep")), "{:?}", d.first());
    }
    let (_, d) = parse("slide\n  text \"{fmt(max([1, (2 + (3))]))}\" size ((2 * (3 + 1)))\n");
    assert!(d.is_empty(), "{d:?}");
}

fn ok(src: &str) -> Vec<Stmt> {
    let (stmts, d) = parse(src);
    assert!(d.is_empty(), "{d:?}");
    stmts
}

#[test]
fn element_with_args_props_and_children() {
    let stmts = ok("slide fill #fff\n  text \"Hi\" size 40 color #112233\n");
    let Stmt::Elem { kind, props, children, .. } = &stmts[0] else { panic!() };
    assert_eq!(kind, "slide");
    assert_eq!(props[0].key, "fill");
    let Stmt::Elem { kind, args, props, .. } = &children[0] else { panic!() };
    assert_eq!(kind, "text");
    assert_eq!(args.len(), 1);
    assert_eq!(props.len(), 2);
}

#[test]
fn values_on_an_element_line_need_parentheses_for_arithmetic() {
    let stmts = ok("rect at 10 -20 h (x * 2)%");
    assert!(matches!(ok("use \"brand.tela\"\ndef card()\n  column\n    content\n").as_slice(), [Stmt::Use { .. }, Stmt::Def { .. }]));
    let Stmt::Elem { props, .. } = &stmts[0] else { panic!() };
    assert_eq!(props[0].values.len(), 2);
    assert!(matches!(props[1].values[0], Expr::Percent(_)));
}

#[test]
fn table_with_header_and_rows() {
    let stmts = ok("let s = table\n  q     v\n  \"Q1\"  10\n  \"Q2\"  12\n");
    let Stmt::Table { columns, rows, .. } = &stmts[0] else { panic!() };
    assert_eq!(columns, &["q", "v"]);
    assert_eq!(rows.len(), 2);
}

#[test]
fn interpolation_and_escapes() {
    let toks = lex(r#""a {x.y} \* b""#, 1).unwrap();
    let Tok::Str(parts) = &toks.toks[0] else { panic!() };
    assert_eq!(parts.len(), 3);
    assert!(matches!(&parts[2], StrPart::Lit(s) if s.contains(LITERAL_STAR)));
}

#[test]
fn a_quoted_text_reads_back_as_the_same_characters() {
    for words in ["plain", "a \"quote\" and a \\ backslash", "{not a value} and *not emphasis*", "two\nlines", "2\u{a0}km"] {
        let toks = lex(&quote(words), 1).unwrap();
        let Tok::Str(parts) = &toks.toks[0] else { panic!("{words}") };
        let read: String = parts
            .iter()
            .map(|p| match p {
                StrPart::Lit(s) => s.replace(LITERAL_STAR, "*"),
                StrPart::Code(_) => panic!("{words}: a value"),
            })
            .collect();
        assert_eq!(read, words);
    }
}

#[test]
fn if_else_and_def() {
    let src = "def kpi(v, label = \"x\")\n  text v\nif a > 1\n  text \"a\"\nelse\n  text \"b\"\n";
    let stmts = ok(src);
    assert!(matches!(&stmts[0], Stmt::Def { params, .. } if params.len() == 2));
    assert!(matches!(&stmts[1], Stmt::If { otherwise, .. } if otherwise.len() == 1));
}

#[test]
fn errors_carry_the_line_and_a_suggestion() {
    let (_, d) = parse("slide\n  text \"a\" colour #fff");
    assert_eq!(d[0].line, 2);
    assert!(d[0].message.contains("did you mean `color`"), "{}", d[0].message);
}

#[test]
fn tabs_are_refused() {
    assert_eq!(parse("slide\n\ttext \"a\"").1.len(), 1);
}

#[test]
fn a_function_or_an_index_touches_its_name_and_a_space_starts_another_value() {
    let stmts = ok("card total (x * 2) fmt(x) xs[0] [1, 2]\n");
    let Stmt::Elem { args, .. } = &stmts[0] else { panic!() };
    assert!(matches!(&args[0], Arg { name: Some(n), value: Expr::Binary(..) } if n == "total"), "{args:?}");
    assert!(matches!(&args[1], Arg { name: None, value: Expr::Call(f, _) } if f == "fmt"), "{args:?}");
    assert!(matches!(&args[2], Arg { name: None, value: Expr::Index(..) }), "xs[0] is an index, so `xs` names nothing: {args:?}");
    assert!(matches!(&args[3], Arg { name: None, value: Expr::List(_) }), "{args:?}");
}

#[test]
fn a_broken_line_loses_only_its_top_level_block() {
    let src = "slide\n  text \"a\"\nslide\n  text \"b\" colour #fff\n\tslide\nslide\n  text \"d\nslide\n  text \"e\"\nif x\n  slide\nelse\n  slide\n";
    let (stmts, d) = parse(src);
    assert_eq!(d.iter().map(|x| x.line).collect::<Vec<_>>(), [4, 5, 7], "{d:?}");
    let broken: Vec<(&str, usize)> = stmts.iter().filter_map(|s| if let Stmt::Broken { head, line, .. } = s { Some((head.as_str(), *line)) } else { None }).collect();
    assert_eq!(broken, [("slide", 3), ("", 5), ("slide", 6)], "each block left out keeps its place: {stmts:?}");
    assert!(matches!(stmts.as_slice(), [Stmt::Elem { .. }, Stmt::Broken { .. }, Stmt::Broken { .. }, Stmt::Broken { .. }, Stmt::Elem { .. }, Stmt::If { otherwise, .. }] if otherwise.len() == 1), "{stmts:?}");
    let (stmts, d) = parse("  text \"stray\"\nslide\n");
    assert!(matches!(stmts.as_slice(), [Stmt::Broken { .. }, Stmt::Elem { .. }]) && d.len() == 1, "{stmts:?}");
}

#[test]
fn a_broken_line_inside_a_slide_leaves_the_other_lines_to_be_read() {
    let (stmts, d) = parse("slide\n  text \"a\" sizee 1\n  row gapp 5\n    text \"deeper\"\n  text \"b\"\n  let = 3\n  text \"c\" fil 2\n");
    assert_eq!(d.iter().map(|x| x.line).collect::<Vec<_>>(), [2, 3, 6, 7], "{d:?}");
    let [Stmt::Broken { head, line: 1, rest, .. }] = stmts.as_slice() else { panic!("{stmts:?}") };
    assert_eq!(head, "slide");
    let [Stmt::Elem { children, .. }] = rest.as_slice() else { panic!("{rest:?}") };
    let shape: Vec<Option<usize>> = children.iter().map(|c| if let Stmt::Broken { line, .. } = c { Some(*line) } else { None }).collect();
    assert_eq!(shape, [Some(2), Some(3), None, Some(6), Some(7)], "the lines under a broken line are not errors of their own: {children:?}");
}

#[test]
fn what_hangs_on_a_broken_line_is_not_reported_again() {
    let (stmts, d) = parse("slide\n  if (1 +\n    text \"a\"\n  else if x\n    text \"b\"\n  else\n    text \"c\"\n  text \"d\"\nlet t = table\n  a b\n  1 2\n  1\n  1 2 3\nlet u = (\n  \"rows\" 1\n");
    let mut lines: Vec<usize> = d.iter().map(|x| x.line).collect();
    lines.sort_unstable();
    assert_eq!(lines, [2, 12, 14], "{d:?}");
    let [Stmt::Broken { rest, .. }, Stmt::Broken { head, name, .. }, Stmt::Broken { name: u, .. }] = stmts.as_slice() else { panic!("{stmts:?}") };
    let [Stmt::Elem { children, .. }] = rest.as_slice() else { panic!("{rest:?}") };
    assert_eq!(children.len(), 2, "the broken if takes its else with it: {children:?}");
    assert_eq!((head.as_str(), name.as_deref(), u.as_deref()), ("let", Some("t"), Some("u")), "a variable left out keeps its name");
}

#[test]
fn a_value_where_none_goes_says_what_the_line_should_be() {
    let said = |src: &str| parse(src).1.first().map_or(String::new(), |d| d.message.clone());
    assert_eq!(said("slide \"The plan\"\n"), "`slide` takes no value, only properties: a text goes on a `text` line under it");
    assert_eq!(said("slide\n  row gap=16\n"), "a property takes its values after a space, without `=`: `gap 16`");
    assert_eq!(said("slide\n  list marker number #C45D0A #E8590C\n"), "`marker` takes 2 values: `#E8590C` is one too many");
    assert_eq!(said("def card()\n  column\n    content \"Title\"\n"), "`content` takes no value: it stands alone where the lines written under a call go");
    assert_eq!(said("slide\n  text \"{x:,}\"\n"), "a `{…}` in a text holds one value, without a format after `:`: to format a number write {fmt(x, 0, \",\")}");
    assert_eq!(said("slide\n  text \"{a b}\"\n"), "a `{…}` in a text holds one value: `b` is left over");
    assert_eq!(
        said("slide\n  text fmt(p, 2) + \" \" + unit\n"),
        "`text` takes 1 value: a value with `+` goes in parentheses, `text (a + b)`, or a text joins values with `{…}`, `text \"{a} {b}\"`"
    );
    assert_eq!(said("slide\n  row gap 8 * 2\n"), "a value with `*` goes in parentheses: `gap (a * b)`");
    assert_eq!(said("slide\n  text \"a\" size 40 + 4\n"), "`size` takes 1 value: a value with `+` goes in parentheses, `size (a + b)`");
}

#[test]
fn a_value_after_the_properties_of_a_call_belongs_before_them() {
    let (_, d) = parse("card size 40 \"Title\"\n");
    assert_eq!(d[0].message, "a value follows the properties of card: values go right after `card`, before its properties");
}

#[test]
fn a_definition_without_values_may_be_written_and_called_with_or_without_parentheses() {
    let plain = ok("def footer()\n  text \"x\"\nslide\n  footer\n");
    let loose = ok("def footer\n  text \"x\"\nslide\n  footer() size 20\n");
    assert!(matches!(&loose[0], Stmt::Def { name, params, .. } if name == "footer" && params.is_empty()), "{loose:?}");
    let Stmt::Elem { children, .. } = &loose[1] else { panic!("{loose:?}") };
    assert!(matches!(&children[0], Stmt::Elem { kind, args, props, .. } if kind == "footer" && args.is_empty() && props.len() == 1), "{children:?}");
    assert_eq!(format!("{:?}", plain[0]), format!("{:?}", loose[0]));
}

#[test]
fn a_table_header_split_at_its_spaces_is_named_as_the_cause() {
    let (_, d) = parse("let m = table\n  measure  MWh saved  Cost\n  \"a\"  10  20\n");
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].line, 3);
    assert_eq!(d[0].message, "this row has 3 values, the table has 4 columns: the header on line 2 reads as measure, MWh, saved, Cost; a column name is one word, so join the words of a name with `_`, as `mwh_saved`");
    let (_, d) = parse("let m = table\n  \"Cost (euros)\"  b\n  1 2\n");
    assert_eq!(d[0].line, 2);
    assert_eq!(d[0].message, "the first line of a table names its columns: one word each, as `cost_euros`, without quotes or brackets");
}

#[test]
fn a_definition_called_with_parentheses_is_shown_the_call_with_spaces() {
    let (_, d) = parse("slide\n  offer_block(o.benefit, o.value)\n");
    assert_eq!(d[0].message, "`offer_block(…)` is not how a definition is called: write its values after the name, separated by spaces: `offer_block o.benefit o.value`");
    let (_, d) = parse("slide\n  card(\"a, b\", n + 1, upper(t)) size 3\n");
    assert_eq!(d[0].message, "`card(…)` is not how a definition is called: write its values after the name, separated by spaces: `card \"a, b\" (n + 1) upper(t)`");
    let (s, d) = parse("slide\n  card()\n  text upper(q)\n");
    assert!(d.is_empty(), "{d:?} {s:?}");
    let (s, d) = parse("def rule_slide(title)\n  slide\n    text title\ndef week(title)\n  rule_slide(title)\n");
    assert!(d.is_empty(), "one value in parentheses is a call: {d:?} {s:?}");
}
