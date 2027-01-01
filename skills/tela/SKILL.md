---
name: tela
description: Make presentation slides by writing Tela, a language for slides, and checking the result with its compiler. Use it whenever slides, a deck or a presentation are to be made with Tela, or a `.tela` file is to be written or changed.
---

# Slides in Tela

Tela is a language for slides: a deck is a text file, one element per line, children indented under their parent. The
compiler `tela` lays it out, measures the text, and writes the slides as PDF, as PNG, or live in its editor.

Before writing a line, read the whole guide, `docs/TELA.md` in the Tela repository (or the output of
`tela reference`, its last two tables). It is short, and every element and property is in it; anything not in it
does not exist.

## The tools

```
tela check DECK.tela --json                 problems as JSON: {"slides": n, "diagnostics": [{"line", "message", "warning", "code"}]}
tela score DECK.tela                        a grade per slide, 0 to 1, and what cost it: words over words, words that do not stand out, edges and gaps almost but not quite in line
tela png DECK.tela -o shots --sheet         every slide on one picture, shots/DECK-sheet.png, four to a row
tela png DECK.tela -o shots --scale 0.5     each slide as shots/DECK-N.png, as the editor shows it
tela png DECK.tela -o shots --slide 3       one slide
tela build DECK.tela -o DECK.pdf            the PDF
```

`png` and `build` write nothing while the deck has errors. A warning is a defect someone will see: text that spills
out of its box, anything that goes past its parent or the slide's margins, a title that ends on one word, text with
too little contrast, a character or a weight the font does not have, a shape that cannot be seen, a bullet typed into a
list item (the list draws its own), the slide number drawn twice, the same value twice in one text. A finished deck has
none. The warnings do not see everything: the pictures are still to be looked at.

## 1. Read the brief

Find, before designing:

- **who** will see it, and **how**: presented live (few words, large type, one idea per slide) or read alone (more
  text, every slide carrying its own sentence);
- **what it is for**: a decision, an approval, a sale, a report. The deck builds toward it;
- **the content**: the numbers, names, quotes and photos the brief gives. Use those, and only those. Never invent a
  figure, a name, a date, a quote or a source; when a slide would need something the brief does not give, leave that
  slide out;
- **the brand**: colours, fonts, logo rules. What the brief fixes is followed exactly, also when it asks for
  something listed below as a default.

## 2. Plan, then question the plan

Write a short plan before the deck:

- **Palette**: 4 to 6 colours with names and hex values. One dominates (60–70% of what is seen), one or two support
  it, one accent is kept for what matters most. The palette comes from the subject, not from habit: if it would suit
  any other deck as well, it is not chosen yet.
- **Type**: one family, or two clearly different ones, with their roles and a scale of 4 or 5 sizes. Built in:
  "Inter", "Archivo", "Space Grotesk", "Fraunces", "Instrument Serif", "JetBrains Mono", each with the weights the
  guide lists (no other weight exists); a brand's own files come in with `use "fonts/Brand-Bold.ttf"`. Pick for the
  subject; Inter is the default everyone reaches for.
- **Grid**: the margins (at least 80 px on 1920 × 1080), the columns, where the title of a content slide sits. Titles
  of slides of the same kind sit at the same place, size and alignment on every slide.
- **Slides**: for each, its one message in a sentence, its form in a small ASCII sketch, and its visual (a chart, a
  big number, a photo, a table, a diagram). Vary the forms: the same layout ten times in a row is a template, not a
  deck.
- **One motif**, repeated across the deck: a shape of photo, a way of drawing numbers, a band of colour that means
  something. Spend boldness in one place and keep the rest quiet.

Then check the plan against what generated slides fall into by default. Each of these is right for some brief, and
wrong as a habit; where the brief leaves you free, do not spend that freedom on one of them:

- a warm cream background with a high-contrast serif and a terracotta accent; near-black with one acid accent;
- one word of every title in the accent colour or in italic (`*word*` in Tela makes it easy: use it when the word
  is the point, not on every title);
- a small capital-letter label above every title; strings joined with middle dots ("A · B · C");
- numbers 01 / 02 / 03 on things that are not a sequence;
- content chopped into identical rounded cards with the same soft shadow;
- a line under the title, or a coloured bar along an edge of the slide or of a card;
- every slide a title and a list; text centred in long lines.

Change what you find, and say what you changed.

## 3. Write the deck

- **A library first** (`brand.tela`, with `use "brand.tela"` in the deck): the colours as `let`, the `deck` line
  (page, background, accent, font, colour), and the pieces the slides repeat as `def` — the footer with
  `{slide_number} / {slide_count}`, a figure with its label. Change a piece once, every slide follows.
- **Kinds of slide as definitions**: a `def` whose body is a `slide` makes slides, so a content slide is written once
  with its padding, its title (`balance`d, at the same place every time), a `column grow 1` holding `content` for
  what is its own, then the footer, which so stays at the bottom and in the flow, never over the content. A dark kind
  sets its own `fill`, `color` and `accent` on its `slide` line, or takes them as a value: `def titled(title, dark =
  false)`.
- **A brand colour too light for text** on the background (the checker reports it under 3:1) gets a darker text
  version beside it; the light one stays for shapes.
- **Names**: variables, definitions and their values cannot be called like a property or an element (`w`, `h`,
  `size`, `page`, `from`, `flow`…); the compiler says so. A colour the caller chooses is a value of the definition,
  because the definition's own text colours win over the call's.
- **Data as data**: numbers in `let rows = table` or `csv("file.csv")`, drawn by a `for`; never the same element
  written out ten times with different numbers.
- **Arranging**: `column`, `row`, `stack` (layers), `grid` (cells in order, `flow down` for columns first); `grow`
  shares the space; `align` and `valign` arrange the children, `place` moves one. `at` takes an element out of the
  flow: use it for what floats, not to position everything.
- **Charts** go in a `plot` with `xrange` and `yrange`: bars are `rect at (x - 0.3) 0 (x + 0.3) value` (0.6 units
  wide) or `rect at x 0 x value w 60` (60 px), lines are `poly zip(xs, ys)`, a label above a bar is
  `text … at x value place top`. A series' colours come from a list: `fill [teal, sky, sun][i]`. A donut's parts
  start at `cumsum` of the shares; `radius` on an `arc` rounds its ends. Axes and labels are drawn the same way on
  every chart; leave the plot `padding` room for its axis labels.
- **Tables** are `table [weights]` with a `row` of cells per line and `line` between rows, `figures tabular` so the
  digits line up, `fmt(x, 0, ",")` for thousands; **lists** are `list`, with `marker` when the dots are not right.
- **Words**: `balance` on titles; `2\ km` keeps a number with its unit; `\n` breaks a line by hand; `strike` and
  `underline` mark words; a label such as a pill is a `text` with `fill`, `padding` and `radius`, and `place left`
  keeps it as wide as its words.
- **Photos**: `image "photo.jpg"` fills a `stack` when it has no size, so a full-bleed photo with words over it is a
  stack with the image first; `fit cover` cuts, `fit contain` shows all; `clip radius 24` on the parent rounds it.
- **Sizes on 1920 × 1080**: titles 64–110, body 30–40, nothing under 22 (captions, sources); one idea per slide
  rather than smaller type. Lines of body text under about 70 characters.

## 4. Check, look, correct

1. `tela check DECK.tela --json` until there are no errors and no warnings.
2. `tela png DECK.tela -o shots --sheet`, then look at the deck as someone seeing it for the first time, not as its
   author: slide 1 is top left, four to a row. Compare slides with each other, not only each with itself. Where the
   sheet is too small to judge (an edge, a small text, a colour), look at that slide alone:
   `tela png DECK.tela -o shots --slide N --scale 0.5`.
3. Correct, look again at the sheet or at the slides you changed, and stop when nothing on the list below is left.

Look for:

- text cut, overflowing, or crowding an edge (margins under 80 px); a title broken one word on its last line; a
  number split from its unit;
- elements overlapping that should not; a footer colliding with content;
- gaps uneven: crowded in one place, empty in another; columns that do not line up;
- text with too little contrast on its background (light grey on cream, dark on dark);
- titles that move between slides of the same kind; charts whose labels look different from chart to chart;
- a slide that is only text when it carries a number, a comparison or a trend that could be seen;
- anything from the brief missing, misspelt or in the wrong order.
