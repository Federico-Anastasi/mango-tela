//! One grade from the measures, against how designers' decks measure. Which way each measure gets worse is fixed here:
//! more edges almost lined up is never better. How much it costs is learned: a slide as bad as the ninth tenth of the
//! designers' slides pays half a point for that measure, and every fault less pays less, down to nothing, so that a
//! better slide always grades higher. Measures that are bad at both ends (too few words, too many) cost nothing inside
//! the designers' range. What must not happen costs a point each, whoever did it.

use super::{Report, Slide};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Worse {
    High,
    Low,
    Both,
}

/// A measure the grade weighs: how it is read, which way it gets worse, and the least difference that counts.
struct Feature<T> {
    name: &'static str,
    worse: Worse,
    step: f32,
    of: fn(&T) -> Option<f32>,
}

fn per_element(n: usize, s: &Slide) -> Option<f32> {
    (s.elements > 1).then(|| n as f32 / s.elements as f32)
}

const SLIDE: [Feature<Slide>; 6] = [
    Feature { name: "near_lines", worse: Worse::High, step: 0.1, of: |s| per_element(s.near_lines, s) },
    Feature { name: "near_gaps", worse: Worse::High, step: 0.05, of: |s| per_element(s.near_gaps, s) },
    Feature { name: "near_edge", worse: Worse::High, step: 0.05, of: |s| per_element(s.near_edge, s) },
    Feature { name: "words", worse: Worse::Both, step: 10.0, of: |s| Some(s.words as f32) },
    Feature { name: "ink", worse: Worse::Both, step: 0.03, of: |s| Some(s.ink) },
    Feature { name: "smallest", worse: Worse::Low, step: 4.0, of: |s| (s.texts > 0).then_some(s.smallest) },
];

const DECK: [Feature<Report>; 3] = [
    Feature { name: "near_sizes", worse: Worse::High, step: 0.05, of: |r| (r.sizes > 1).then(|| r.near_sizes as f32 / r.sizes as f32) },
    Feature { name: "near_colors", worse: Worse::High, step: 0.05, of: |r| (r.colors > 1).then(|| r.near_colors as f32 / r.colors as f32) },
    Feature { name: "drift", worse: Worse::High, step: 0.5, of: |r| (!r.slides.is_empty()).then(|| r.drift as f32 / r.slides.len() as f32) },
];

/// For each measure, the tenth, the middle and the ninth tenth of the designers' slides (or decks).
#[derive(Debug, Clone, PartialEq)]
pub struct Calibration {
    slide: Vec<[f32; 3]>,
    deck: Vec<[f32; 3]>,
    /// How many slides and decks it was learned from.
    pub from: (usize, usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Grade {
    /// Each slide's grade, from 0 to 1, with what cost it.
    pub slides: Vec<(f32, Vec<(&'static str, f32)>)>,
    /// The deck's: its slides' average, less what the deck as a whole costs.
    pub deck: f32,
    pub faults: Vec<(&'static str, f32)>,
}

impl Calibration {
    pub fn learn(reports: &[Report]) -> Self {
        let slides: Vec<&Slide> = reports.iter().flat_map(|r| &r.slides).collect();
        let slide = SLIDE.iter().map(|f| tenths(slides.iter().filter_map(|s| (f.of)(s)).collect())).collect();
        let deck = DECK.iter().map(|f| tenths(reports.iter().filter_map(|r| (f.of)(r)).collect())).collect();
        Calibration { slide, deck, from: (slides.len(), reports.len()) }
    }

    /// Learned from the SlidesCarnival decks (CC BY 4.0) with `tela score --learn`.
    pub fn built_in() -> Self {
        Self::from_json(include_str!("designers.json")).expect("the built-in calibration reads")
    }

    pub fn to_json(&self) -> String {
        let named = |fs: &[&'static str], qs: &[[f32; 3]]| fs.iter().zip(qs).map(|(n, q)| (n.to_string(), serde_json::json!(q))).collect::<serde_json::Map<_, _>>();
        let v = serde_json::json!({
            "slides": self.from.0,
            "decks": self.from.1,
            "slide": named(&SLIDE.map(|f| f.name), &self.slide),
            "deck": named(&DECK.map(|f| f.name), &self.deck),
        });
        serde_json::to_string_pretty(&v).expect("a calibration is JSON")
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let read = |group: &str, name: &str| -> Result<[f32; 3], String> {
            let q = v[group][name].as_array().filter(|a| a.len() == 3).ok_or(format!("the calibration has no {group} measure {name}"))?;
            let n = |i: usize| q[i].as_f64().map(|x| x as f32).ok_or(format!("{group} {name} is not three numbers"));
            Ok([n(0)?, n(1)?, n(2)?])
        };
        let count = |key: &str| v[key].as_u64().map(|n| n as usize).ok_or(format!("the calibration does not say how many {key}"));
        Ok(Calibration {
            slide: SLIDE.iter().map(|f| read("slide", f.name)).collect::<Result<_, _>>()?,
            deck: DECK.iter().map(|f| read("deck", f.name)).collect::<Result<_, _>>()?,
            from: (count("slides")?, count("decks")?),
        })
    }
}

fn tenths(mut v: Vec<f32>) -> [f32; 3] {
    if v.is_empty() {
        return [0.0; 3];
    }
    v.sort_by(f32::total_cmp);
    let at = |p: f32| v[((v.len() - 1) as f32 * p).round() as usize];
    [at(0.1), at(0.5), at(0.9)]
}

fn cost<T>(f: &Feature<T>, q: [f32; 3], of: &T) -> f32 {
    let Some(x) = (f.of)(of) else { return 0.0 };
    let half = |past: f32, span: f32| 0.5 * past.max(0.0) / span.max(f.step);
    match f.worse {
        Worse::High => half(x, q[2]),
        Worse::Low => half(q[1] - x, q[1] - q[0]),
        Worse::Both => half(x - q[2], q[2] - q[1]) + half(q[0] - x, q[1] - q[0]),
    }
}

pub fn grade(r: &Report, cal: &Calibration) -> Grade {
    let slides: Vec<(f32, Vec<(&'static str, f32)>)> = r
        .slides
        .iter()
        .map(|s| {
            let mut faults: Vec<(&'static str, f32)> = [("overlaps", s.overlaps), ("low_contrast", s.low_contrast), ("off_page", s.off_page)].into_iter().filter(|(_, n)| *n > 0).map(|(k, n)| (k, n as f32)).collect();
            faults.extend(SLIDE.iter().zip(&cal.slide).map(|(f, q)| (f.name, cost(f, *q, s))).filter(|(_, c)| *c > 0.0));
            ((-faults.iter().map(|(_, c)| c).sum::<f32>()).exp(), faults)
        })
        .collect();
    let faults: Vec<(&'static str, f32)> = DECK.iter().zip(&cal.deck).map(|(f, q)| (f.name, cost(f, *q, r))).filter(|(_, c)| *c > 0.0).collect();
    let average = if slides.is_empty() { 0.0 } else { slides.iter().map(|(g, _)| g).sum::<f32>() / slides.len() as f32 };
    let errors = if r.errors > 0 { 0.0 } else { 1.0 };
    Grade { deck: errors * average * (-faults.iter().map(|(_, c)| c).sum::<f32>()).exp(), slides, faults }
}
