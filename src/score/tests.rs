use super::*;
use std::collections::HashMap;

fn scored(src: &str) -> Report {
    let mut fonts = FontSet::new();
    let c = crate::compile(src, &HashMap::<String, String>::new(), &mut fonts);
    assert!(c.diagnostics.iter().all(|d| d.warning), "{:?}", c.diagnostics);
    score(&c, &fonts)
}

fn slide(body: &str) -> Slide {
    let mut r = scored(&format!("slide\n{body}"));
    r.slides.remove(0)
}

#[test]
fn texts_lined_up_exactly_are_in_order_and_a_few_pixels_off_are_not() {
    let exact = slide("  text \"Title\" at 200 200 size 80\n  text \"Body text\" at 200 400 size 40\n");
    assert_eq!(exact.near_lines, 0, "{exact:?}");
    let off = slide("  text \"Title\" at 200 200 size 80\n  text \"Body text\" at 206 400 size 40\n");
    assert_eq!(off.near_lines, 1, "{off:?}");
    let apart = slide("  text \"Title\" at 200 200 size 80\n  text \"Body text\" at 320 400 size 40\n");
    assert_eq!(apart.near_lines, 0, "set clearly apart is a choice: {apart:?}");
}

#[test]
fn centred_texts_of_different_widths_are_lined_up_by_their_centres() {
    let s = slide("  column w 1920 align center gap 40 at 0 300\n    text \"A long centred title\" size 80\n    text \"Short\" size 40\n");
    assert_eq!(s.near_lines, 0, "{s:?}");
}

#[test]
fn a_text_inside_its_card_is_measured_by_padding_not_alignment() {
    let s = slide("  stack at 200 200 w 600 h 200 padding 8 fill #EEE\n    text \"In a card\" size 40\n");
    assert_eq!(s.near_lines, 0, "{s:?}");
}

#[test]
fn the_parts_of_an_icon_are_one_element() {
    let s = slide("  ellipse at 200 200 w 70 h 70 fill #333\n  ellipse at 220 215 w 8 h 8 fill #FFF\n  ellipse at 245 216 w 8 h 8 fill #FFF\n  rect at 205 240 w 60 h 6 fill #333\n  text \"Beside the icon\" at 300 210 size 40\n");
    assert_eq!(s.elements, 2, "{s:?}");
    assert_eq!(s.near_lines, 0, "{s:?}");
}

#[test]
fn an_element_almost_on_the_edge_of_the_slide_is_counted() {
    assert_eq!(slide("  rect at 0 0 w 600 h 1080 fill #333\n").near_edge, 0, "bleeding off the edge is a choice");
    assert_eq!(slide("  rect at 5 0 w 600 h 1080 fill #333\n").near_edge, 1);
}

#[test]
fn text_over_text_is_an_overlap() {
    let s = slide("  text \"First words\" at 200 200 size 60\n  text \"Second words\" at 220 210 size 60\n");
    assert_eq!(s.overlaps, 1, "{s:?}");
    assert_eq!(slide("  text \"First words\" at 200 200 size 60\n  text \"Second words\" at 200 400 size 60\n").overlaps, 0);
}

#[test]
fn contrast_is_read_from_what_is_drawn_behind_the_words() {
    assert_eq!(slide("  text \"Pale\" at 200 200 size 60 color #DDD\n").low_contrast, 1, "pale grey on white");
    assert_eq!(slide("  text \"Dark\" at 200 200 size 60 color #222\n").low_contrast, 0);
    let on_dark = slide("  rect at 100 100 w 800 h 300 fill #111\n  text \"White\" at 200 200 size 60 color #FFF\n");
    assert_eq!(on_dark.low_contrast, 0, "{on_dark:?}");
    let lost = slide("  rect at 100 100 w 800 h 300 fill #111\n  text \"Black\" at 200 200 size 60 color #222\n");
    assert_eq!(lost.low_contrast, 1, "{lost:?}");
}

#[test]
fn text_past_the_edge_of_the_slide_is_off_the_page() {
    assert_eq!(slide("  text \"Unbreakable\" at 1800 200 size 60\n").off_page, 1);
    assert_eq!(slide("  text \"Inside\" at 200 200 size 60\n").off_page, 0);
}

#[test]
fn gaps_almost_equal_are_counted_and_equal_ones_are_not() {
    let even = slide("  rect at 200 100 w 400 h 100 fill #333\n  rect at 200 240 w 400 h 100 fill #333\n  rect at 200 380 w 400 h 100 fill #333\n");
    assert_eq!(even.near_gaps, 0, "{even:?}");
    let uneven = slide("  rect at 200 100 w 400 h 100 fill #333\n  rect at 200 240 w 400 h 100 fill #333\n  rect at 200 386 w 400 h 100 fill #333\n");
    assert_eq!(uneven.near_gaps, 1, "{uneven:?}");
}

#[test]
fn sizes_and_colours_almost_the_same_are_counted_on_the_deck() {
    let r = scored("slide\n  text \"A\" at 200 200 size 40 color #333\n  text \"B\" at 200 400 size 42 color #3A3A3A\n  text \"C\" at 200 600 size 80 color #E05A00\n");
    assert_eq!(r.near_sizes, 1, "{r:?}");
    assert_eq!(r.near_colors, 1, "{r:?}");
}

#[test]
fn the_grade_is_one_for_what_designers_do_and_falls_with_each_fault() {
    let clean = "  text \"Title\" at 200 200 size 80\n  text \"Body text here\" at 200 400 size 40\n";
    let cal = Calibration::learn(&[scored(&format!("slide\n{clean}slide\n{clean}"))]);
    let of = |body: &str| grade(&scored(&format!("slide\n{body}")), &cal);
    let good = of(clean);
    assert_eq!(good.slides[0].0, 1.0, "{good:?}");
    let off = of("  text \"Title\" at 200 200 size 80\n  text \"Body text here\" at 207 400 size 40\n");
    assert!(off.slides[0].0 < 1.0 && off.slides[0].1.iter().any(|(k, _)| *k == "near_lines"), "{off:?}");
    let over = of("  text \"Title\" at 200 200 size 80\n  text \"Body text here\" at 210 210 size 40\n");
    assert!(over.slides[0].1.iter().any(|(k, _)| *k == "overlaps"), "{over:?}");
    assert!(over.deck < good.deck && off.deck < good.deck);
    assert_eq!(Calibration::from_json(&cal.to_json()), Ok(cal.clone()));
    assert!(Calibration::built_in().from.0 > 500, "learned from the designers' slides");
}

#[test]
fn the_same_element_a_few_pixels_off_on_another_slide_is_drift() {
    let same = scored("slide\n  text \"Title one\" at 120 100 size 80\nslide\n  text \"Title two\" at 120 100 size 80\n");
    assert_eq!(same.drift, 0, "{same:?}");
    let moved = scored("slide\n  text \"Title one\" at 120 100 size 80\nslide\n  text \"Title two\" at 126 100 size 80\n");
    assert_eq!(moved.drift, 1, "{moved:?}");
    let other_words = scored("slide\n  text \"A short title\" at 120 100 size 80\nslide\n  text \"A much longer title here\" at 120 106 size 80\n");
    assert_eq!(other_words.drift, 1, "{other_words:?}");
}
