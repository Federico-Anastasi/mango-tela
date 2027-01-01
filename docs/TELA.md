# Tela

Tela is a language for slides. A deck is a text file: one element per line, children indented under their parent.
The compiler lays the elements out, measures and breaks the text, and writes SVG pages for the editor, and PDF,
PowerPoint or PNG files.

```
use "brand.tela"

slide padding 120 gap 32
  text "Q3 was our *best quarter* yet." size 76 weight bold
  row gap 24 grow 1
    rect grow 2 fill #DDD8CE radius 12
    rect grow 1 fill accent radius 12
```

## Lines

- **Indentation** is made of spaces and nests an element inside the one above. Tabs are refused.
- `//` starts a comment.
- A deck is UTF-8 text: any character is written as it is, in the text and in names of files: `"€ 1,061"`, `"Città"`.
  A backslash in a text knows only `\n`, `\ ` (a space that does not break), `\*`, `\"`, `\\`, `\{` and `\}`.
- An element line is its name, then its values, then its properties: `text "Hello" size 40 color #fff`.
- On an element line, values are simple: a number, a text in quotes, a colour (`#RGB`, `#RRGGBB`, `#RRGGBBAA`), a
  name, a call such as `max(xs)` or an index such as `xs[0]` (touching the name: after a space, the parentheses or
  brackets start another value), or an expression in parentheses. Arithmetic goes in parentheses:
  `h (r.value / top * 80)%`.
- A bare name in a property is a keyword when it is not a variable: `align center`, `weight bold`. In an expression
  `none` is the keyword itself, so a paint can be chosen away: `fill if(m.top, #FCEBDD, none)`.
- Names of properties and elements are taken: a variable, a loop variable, a definition or one of its values cannot
  be called `w`, `h`, `size`, `page`, `from` or any other of them, and the compiler says so on the line that names it.

## The deck

A `deck` line, usually first and often in a brand library, sets the page and what every slide starts from: `page`
(1920 1080 unless given), the slides' `fill`, the `accent` of `*emphasis*`, and the text properties all text inherits.

```
deck page 1920 1080 fill #F6F4EF accent #E8590C font "Archivo" size 32 color #14161B
```

## Arranging

Every container arranges its children with two words, one per direction, always named the same way:

- `align left|center|right|stretch` across the width, `valign top|middle|bottom|stretch` down the height;
- along the direction children follow one another (across a row, down a column) they can also be spread:
  `between`, `around`, `evenly`. Across it they can be stretched; to fill the length, give children `grow`.

`grow` shares the whole room by weight: `grow 3` and `grow 2` in a row of 1000 px are 600 and 400 px, whatever they
hold; what does not fit is reported. The columns of a `grid` or a `table` are as exact. A width written on a child of a
row, or a height on a child of a column, is kept: a 36 px swatch beside a long text stays 36 px. `space` is empty room
that grows, so a footer written after `space` sits at the bottom of the slide and keeps its room in the flow; when
what comes before it grows too, they share the room, so a slide's content goes in a `column grow 1` instead.

One child can sit elsewhere with `place`: sideways in a column (`left`, `center`, `right`, `stretch`), up or down in
a row (`top`, `middle`, `bottom`, `stretch`), anywhere in a stack (also `top_left` … `bottom_right`). In a stack, a
word that names one direction moves the child in that direction only: `place left` keeps it stretched down the
height, or wherever the stack's `valign` puts it. `at x y` takes an element out of the flow and puts it at that
distance from the parent's top left corner.

On a `text`, `align` arranges its lines.

## Text

In a text, `*word*` takes the accent colour and `**word**` is bold; a star without its pair is a star, and `\*` is
always one. `\n` is a new line, `\ ` (a backslash before a space) a space that does not break, as in `2\ km`, and
`{expression}` inserts a value: `"{r.month}: {fmt(r.revenue, 1)}"`. `span` lines inside a `text` add pieces with their
own style. Text properties are inherited by everything inside the element that sets them, `accent` too, so a dark
slide can have its own: `slide fill ink color paper accent lime`.

`balance` breaks a title's lines to even lengths instead of leaving one word on the last; `figures tabular` makes
all digits as wide, so numbers line up in a table (`lining` and `oldstyle` choose their height). `underline` and
`strike` draw a line under or through the words, at the depth and thickness the font gives, in the text colour or
their own (`underline orange`); `none` takes them off one span:

```
text "Q3 revenue rose " size 52
  span "61%" weight bold underline
  span " on last year."
```

Six families are built in, all under the SIL Open Font License, with these weights:

| family | weights | italic |
|---|---|---|
| "Inter" | 400, 500, 600, 700, 800, 900 | 400 |
| "Archivo" | 400, 500, 600, 700, 900 | 400 |
| "Space Grotesk" | 400, 500, 700 | – |
| "Fraunces" | 300, 400, 600, 900 | 400 |
| "Instrument Serif" | 400 | 400 |
| "JetBrains Mono" | 400, 700 | 400 |

A weight a family lacks is drawn in the nearest one, with a warning. A deck, or a
library it uses, brings its own with
`use "fonts/Brand-Bold.ttf"` (TrueType or OpenType, one file per weight and style, from the deck's folder); then
`font "Brand"` names its family, as the file declares it. The PDF embeds it and the editor shows it.

## Variables, data, loops

```
let orange = #E8590C
let sales = csv("sales.csv")        // a list of rows; 12 and -3.5 become numbers, true and false booleans
let moves = table
  name                body
  "A lighter frame"   "Two kilos off the city model."
  "Repairs in a day"  "Every shop fixes a bike before closing time."

slide
  for r in sales
    text "{r.month}: {r.revenue}"
  for i, m in moves
    text "{i + 1}. {m.name}"
  if len(sales) > 12
    text "More than a year"
  else if len(sales) > 6
    text "A long year"
  else
    text "A short year"
```

`sales.revenue` is the list of that column. A column name of a `table` is one word (letters, digits, `_`), as `mwh_saved`. Files are read from the deck's folder. Inside a slide, `slide_number` is
its number from 1 and `slide_count` the number of slides, also inside a definition such as a footer:
`text "{slide_number} / {slide_count}"`.

A variable does not change once it has a value. Each turn of a loop has its own variables, so a `let` inside a loop
cannot name a variable from outside it: to add up values use `sum(…)`.

An index picks from a list, also of colours: `fill [teal, sky, sun][i]` gives each series its own.

**Functions**: `min`, `max`, `sum`, `cumsum` (the running totals of a list), `avg`, `len`, `abs`, `floor`, `ceil`,
`round(x, decimals)`, `mod(a, b)` (what is
left of `a` after taking out `b` as many times as it fits, never negative), `sin` and `cos` of an
angle in degrees turning as in `arc` (a point at angle `a` on a circle of radius `r`: `r * sin(a)` across,
`-r * cos(a)` down), `fmt(x, decimals, thousands, point)` (the marks are optional texts: `fmt(12400, 0, ",")` is
"12,400", `fmt(1234.5, 1, ".", ",")` is "1.234,5"),
`str`, `upper`, `lower`, `join(list, separator)`, `range(n)` or `range(a, b)`, `if(condition, then, else)` (only the
branch taken is computed),
`alpha(colour, opacity)`, `mix(colour, colour, amount)`, `gradient(angle, colour, …)`, `radial(colour, …)`, `csv(file)`,
`series(values, [lowest], [highest])` (numbers as points across a box, for `poly`), `zip(xs, ys)` (pairs, for `poly` in
a plot). Operators: `+ - * /`, `== != < > <= >=`, `and`, `or`, `not`; `+` joins texts.

## Definitions and libraries

A definition is a piece made of elements, used like an element and called by its name: `footer`. One without values
can also be written `def footer` and called `footer()`. Its values can have defaults, `def card(title, tone = muted)`, and are given in order, or by name in the
form of a property, `kpi value "€4.8M" label "Revenue"`, before or after the properties: values given by name take
their place and the others fill the rest in order. A variable named like one of the values is given in parentheses,
`kpi (label)`. Properties written on the call apply to what it produces as if written on it, and text properties are
inherited inside it (the definition's own win, so a colour the caller should choose is one of its values). `xrange`
and `yrange` shape what is drawn inside a plot, so they go on the plot itself and are given to a definition as values.

A definition sees its own values and variables and those of the deck and its libraries, not those of the lines that
call it: what it needs from there is given to it as a value. A `content` line marks where the lines written under the
call go; they see the caller's variables.

```
def card(title)
  column padding 48 gap 16 fill #FFFFFF radius 24 shadow 40
    text title size 40 weight bold
    content

slide
  row gap 32
    card "Revenue" grow 1
      text "€4.8M" size 96 weight bold
```

`scale` makes any element, or what a call makes, larger or smaller with everything it holds: `device 760 scale 0.65`
draws the device at 65 %, its ring and shadow too, and the layout makes room for the scaled size. It is the way to
size a piece drawn with fixed numbers.

A definition can make a whole slide: written at the top level, its call is a slide, so a deck's kinds of slide are
written once, with their padding, title and footer, and each slide gives only what is its own:

```
def titled(title)
  slide padding 100 120 80 120 gap 48
    text title size 64 weight bold balance
    column grow 1
      content
    footer

titled "Q3 was our best quarter"
  row gap 32 grow 1
    card "Revenue" grow 1
```

`use "file.tela"` brings in another file's deck settings, variables and definitions. A library holds no slides (data is read with `csv("file.csv")`, not `use`); it can
use other libraries. A brand is a library: its colours, fonts, deck line and pieces, so every deck that uses it stays
on brand.

## Images

`image "photo.jpg"` draws a PNG, JPEG or WebP file from the deck's folder. Given only `w` or only `h`, the other
follows the picture's proportions; given both, `fit cover` (the default) fills the box and cuts what is beyond it,
`fit contain` shows all of the picture inside the box. `radius` rounds its corners, `fill` is drawn under the picture
(where `contain` or a transparent PNG leaves it uncovered) and `stroke` over its edge.

A photo never makes its parent grow: when space is short it gives up its height or width and is cut, as with `cover`.
In a stack, a photo with neither `w`, `h` nor `ratio` fills the whole stack, which makes it a background for what is
written over it:

```
stack grow 1 clip radius 18
  image "photos/street.jpg"
  text "Seven in ten bikes ride to work." size 76 weight bold place bottom_left padding 80
```

```
row grow 1
  image "photos/street.jpg" grow 1
  column grow 1 padding 120 valign middle
    text "Seven in ten bikes ride to work." size 76 weight bold
```

## Lists

A `list` puts a marker before each of its children: `•` unless `marker` says otherwise (a text such as `"–"` or
`"→"`, `number` for 1. 2. 3., or `none`), in the text colour or in the colour written after it. The marker takes the
type of the item's first line, so the two share a baseline. `gap` is the space between items, then between marker
and item. A list inside a list has no marker of its own: it sits under the item before it, one step in.

```
list gap 36 24 size 40 marker number #E8590C
  text "Steel prices" weight bold
  list marker "–" #6B6F78 size 30
    text "Up 9% since July; the frame contract is fixed until March."
  text "Rentals in winter" weight bold
```

## Tables

`table [3, 2, 2]` has columns by weight, as a `grid`. Each `row` inside it is a row of the table and its children
are its cells, one per column, lined up with the cells of the other rows; the row's `fill`, `stroke` and `radius`
are drawn across the whole table behind its cells. A `line` (or a `rect`, or `space`) between rows takes a row of its
own across the table; anything else goes inside a row. `align` and `valign`, on the table or on a row, place the
cells in their columns and rows; `place` places one cell, and `place left` keeps a cell such as a coloured label
as wide as its words instead of its column. Spacing comes from the cells' `padding`, or from the table's `gap`. A
table is as tall as its rows, unless its parent stretches it.

```
table [3, 2, 2] valign middle figures tabular
  row color #6B6F78 size 22 upper
    text "Model" padding 0 24 18 24
    text "Bikes" padding 0 24 18 24 align right
    text "Margin" padding 0 24 18 24 align right
  line stroke #14161B 2
  for m in models
    row fill if(m.name == "City", #FCEBDD, none)
      text m.name weight semibold padding 26 24
      text fmt(m.bikes, 0, ",") padding 26 24 align right
      text "{m.margin}%" padding 26 24 align right
    line stroke #DDD8CE 1
```

## Plots

A `plot` is a stack with data coordinates, which fill the plot inside its `padding` (room for the labels of an axis).
Inside it, `poly` takes data points and `at` places an element on a data point, with `place` saying on which side of
the point the element sits: without `place` it is centred on the point; `place top` puts it above, `place right` to
the right, and `place top_right` above and to the right, so its bottom left corner is on the point. With two points,
`at x1 y1 x2 y2` makes the element the box between them, in data units; where the two share an x or a y, that side
comes from `w` or `h`: `rect at 3 0 3 482 w 70` is a bar 70 pixels wide from 0 up to 482, `rect at 2.7 0 3.3 482` a
bar 0.6 units wide, `row at start lane end lane h 44` a bar of a Gantt chart.

```
plot w 1600 h 500 xrange 0 24 yrange 0 6
  poly zip(day.hour, day.sun) smooth area fill gradient(180, #22D3EE80, #22D3EE00) stroke #22D3EE 6
  ellipse at 20 4.4 w 30 h 30 fill #F472B6
  text "8 pm" at 19.6 4.4 place left
  for hr in day.hour
    text "{hr}:00" at hr 0 place bottom padding 16 0 0 0
```

## Speaker notes

`notes` lines in a slide hold what the speaker says over it. They are never drawn: they show in the editor's presenter
view and in the PDF with notes, where each slide sits over its notes. Several are paragraphs, in order; a definition
can speak for the slide it is on.

```
slide padding 100
  notes "Open with the number, then pause."
  notes "Then the three reasons, one at a time."
  text "40 loads a day" size 96 weight bold
```

## Errors and warnings

Every message names its line. Errors stop only the slide they are in: a line that cannot be read loses the block it
belongs to (a line at the left edge and the lines indented under it), and the other slides still compile. An error
in a library is reported on its `use` line, and the rest of the library is still brought in. In the editor a slide
with an error keeps its place, shown grey as it was before the error, until the error is fixed.

Warnings point at what compiles but looks wrong:

- text that spills out of its box, a word wider than its box, or text past the edge of the slide, with the side and the pixels;
- anything in the flow that goes past its parent's room inside the padding, with the side and the pixels;
- a title (size 56 or more) whose last line is one word, or a line broken by hand that is too wide and wraps;
- text with too little contrast, under 3:1, with what is drawn behind it, wherever the shapes sit in the file: the
  message gives both colours and the words, as in `#C7D92D on #FF5620, 1.4:1 (the words "Net new")`. Behind a text is what was drawn before it at the
  places where its words lie, a fill that lets colour through included, a gradient at the colour it has there and a
  PNG or WebP at its pixels. A text over the edge of a shape is judged where it stands out least, leaving out the
  worst tenth of its places. A JPEG, a ring, a curve and a rotated picture have no known colour and are not judged;
  `tela score` reads the finished page;
- a shape that cannot be seen, with no width or height, or a `dash` with no stroke to cut; an image with no room;
- a character the fonts cannot draw, a weight or an italic the font does not have (the nearest face is drawn).
- a bullet sign typed at the start of a list item (`•`, `-`, `*`, `–`, `—`, `·` and a space), which the list draws
  again; a slide that draws `{slide_number}` in two texts, with the line of the second; the same variable or field in
  two `{…}` of one text, also as the first value of `fmt`, `round`, `str`, `upper` or `lower`, which shows one value twice.

What is placed with `at`, on a plot's data, or inside a `clip` may stand out on purpose and is not reported. A
warning repeated on the same line, by a loop or a definition used many times, is said once.

## PowerPoint

`tela build deck.tela -o deck.pptx` writes a PowerPoint file, and the editor's Export menu has the same under
"PowerPoint". The file is made of what PowerPoint has for each thing, where Tela put it, so it can be edited there:

- a `text` is a text box with its font, size, colour, weight, italic, underline, strike and letter spacing as text
  properties. Each line ends where Tela broke it, so the words wrap as in the editor; with `--reflow` PowerPoint
  breaks the lines itself, in a box a little wider than Tela's. A `{slide_number}` in a text is PowerPoint's own
  slide number field, so it stays right when slides are moved there; `{slide_count}` has no field and is written
  as the number it was.
- a `list` is one text box of bulleted or numbered paragraphs, a list inside it one level deeper; a `table` is a
  PowerPoint table, with the `line` between rows as the border of the cells and the row's `fill` as the cells' fill.
  When something in one cannot be written that way, it is written as shapes: a list with a fill or an outline, a
  table with a cell that is not a text.
- shapes are shapes: rectangles with their corners, ellipses, lines, polys and arcs, with gradients, dashes, opacity,
  `rotate` (a turned group) and `shadow` (PowerPoint's own, close to the preview's but not the same). The slide's
  `fill` is the slide's background. An `image` keeps its crop, corners and opacity, and the `notes` of a slide are its
  speaker notes. The deck line's colours and font are the colours and font of the file's theme.
- a `plot` is shapes, not a chart.

The fonts the deck uses travel inside the file, each face once and whole, so PowerPoint draws them on a computer that
does not have them installed and the text can be edited there in the same typeface. A font with PostScript outlines
(an `.otf` with a CFF table), one in a collection, or one whose licence forbids embedding stays out, and the compiler
says so: PowerPoint then shows another typeface, with other widths, unless that font is installed. A weight in between
is written by the name its font is installed under ("Archivo SemiBold", "Fraunces Black", "Inter Medium"), which
`import` reads back as that weight. A font a deck brings whose file has no such name is written as the regular or the
bold of its family, and the compiler says so.

Not written: OpenType `figures`, the colour of a `strike`, a row's outline and rounded corners in a table, a
`shadow` on a text with no fill (it would shade the letters). A shape with a fill and an outline under `opacity` is
faded in two, so where they overlap it is darker than in the preview. A number marker is left-aligned where the layout
right-aligned it ("9." and "10." do not end together). Rows of a table may grow if PowerPoint's font is wider.

A `clip` is cut where it can be: a picture or a flat rectangle that stands out of it is cut to its box and corners. Text
that stands out is written whole, with a warning; a shape that stands out makes everything the clip holds one picture
of its box, with a warning. `--strict` refuses the deck instead of writing either, and nothing is written. The
warnings, and the weights written as another, are listed on the standard error stream, one to a line, with the line of
the deck.

## Command line

```
tela serve [FOLDER] [--port N]                          the editor for the decks in FOLDER; /?deck=PATH opens one
tela build DECK.tela [-o OUT.pdf] [--notes]             the PDF of a deck, or each slide over its notes
tela build DECK.tela -o OUT.pptx [--reflow] [--strict]  a PowerPoint file
tela check DECK.tela [--json]                           errors and warnings, one per line, or as JSON
tela score DECK.tela [--json] [--against FILE.json]     how well the deck is made, slide by slide
tela score --learn FOLDER -o FILE.json                  the ranges of the decks in FOLDER, to grade against
tela png DECK.tela [-o FOLDER] [--scale S] [--slide N]  each slide as FOLDER/DECK-N.png
tela png DECK.tela --sheet [-o FOLDER] [--scale S]      every slide on one picture, four to a row
tela fit DECK.tela --line N (--to X Y | --by DX DY)     the changes that put an element there, best first
tela import DECK.pptx [-o FOLDER] [--json] [--tidy]     a PowerPoint deck as Tela, and what did not come across
tela reference                                          the two tables below
tela mcp [--http ADDR [--token SECRET]]                 the tools for a model, over the Model Context Protocol
```

`mcp` serves `check`, `score`, `png` (as images), `build` and `reference` as tools for a model, and `edit`, the editor
in the conversation, for a client that shows apps. The model sends the whole deck and the files it reads with each
call; nothing is kept or written. On stdin and stdout it is what a desktop
client or Claude Code starts; with `--http` it is a server at `/mcp`, or at `/mcp/SECRET` with `--token`, for a
connector reached over the network.

`score` measures the slides as they are drawn, with nobody to ask. First what must not happen: texts whose letters
cover each other (`overlaps`), texts with a part that does not stand out 3:1 from what is drawn behind it, a photo
included (`low_contrast`), lines of words past the edge of the slide (`off_page`). Then what is almost, but not quite,
in order, since a slide made with care lines things up exactly or sets them clearly apart: pairs of elements whose
edges or centres are 2.5 to 12 pixels apart (`near_lines`), edges that far from the edge of the slide (`near_edge`),
neighbours in a row or a column whose gaps differ by that much (`near_gaps`). An element is a text, a picture, a shape,
or a small drawing made of shapes that touch; what holds another is measured by its padding, not by lining up. For
each slide it also gives `elements`, `words`, `ink` (the share of the slide covered by letters), `balance` (how far
the weight of what is drawn sits from the middle, 0 to 1), `hierarchy` (the largest text over the size most words
have) and `smallest` (the smallest text, in pixels of a slide 1920 wide). For the deck: `errors` and `warnings` as
`check` counts them, `sizes` and `colors` used with the pairs of them almost the same (`near_sizes`: within a tenth;
`near_colors`: close to the eye but not the same), and `drift`, pairs of the same element on two slides a few pixels
from each other. Pixels are those of a slide 1920 wide; on another size they scale with its width.

Each slide and the deck get a `grade` from 0 to 1, with the `faults` that cost it. A text over another, a text that
does not stand out or one off the slide costs a point each. The other measures are weighed against how designers'
slides measure: a slide with as many near misses as the worst tenth of theirs pays half a point for it, and fewer pay
less, down to nothing; too few or too many words, or too little or too much ink, cost only outside their range. The
deck's grade is its slides' average, less what sizes, colours and drift cost, and 0 if the deck has errors. The ranges
built in were learned from 44 SlidesCarnival decks (CC BY 4.0); `tela score --learn FOLDER -o FILE.json` learns them
from every deck in a folder that compiles, and `--against FILE.json` grades with them.

`fit` finds the rule of the layout that puts the element on line N where a person would drag it: its top left corner
at X Y on the slide, or moved by DX DY. It tries other places among its neighbours, its own padding, the gap and the
padding of what holds it, its side across, and how its container arranges what it holds; it lays each one out and
lists them best first, by how near the element lands, how much the rest of the slide moves and how much code
changes. A free position with `at` comes last. `-o OUT.tela` writes the deck with the best one.

`import` reads a PowerPoint deck and writes `FOLDER/DECK.tela` (FOLDER is `DECK`, beside the .pptx, unless `-o` says
otherwise), `DECK-brand.tela` and the pictures in `FOLDER/media/`. The brand holds the theme: its colours as
variables (`accent1`, `dk1`, …), its font on the `deck` line, and what the master and the layouts draw behind every
slide as definitions the slides call. The shapes are written in rows and columns, as a person would write them: the
slide's `padding`, the `gap` between shapes that follow one another, `align` and `place` where they line up, a `stack`
for a box with others on it; the slide is split where the room is widest, then each part again, so cards side by side
are columns in a row. Two texts whose boxes run a little into each other, by their line height, are a `stack` as tall
as the two, the second with `place bottom`. Each slide is laid
out and every shape checked against where it was; one that would land more than two pixels away, or that crosses
others, keeps its place with `at`, written where it comes in the order of drawing. Groups whose shapes sit side by
side are taken apart into the rows and columns; a group whose shapes cross, as an icon's do, stays a drawing in a
`stack`. A free-form outline that is a box, a box with rounded corners or an ellipse is written as a `rect` (with its
`radius`) or an `ellipse`. Text keeps its runs as `span` lines, bulleted paragraphs become lists, tables become tables. Fonts the deck uses
are drawn in the nearest of the built-in families, and a symbol they cannot draw (such as a bullet written ➢ or ✔) is the
nearest one they can (► or ✓), listed with the rest. What could not be carried over, and what only approximately,
goes to stderr one line each (`--json` for a program): charts and embedded objects become labelled frames, a
SmartArt diagram becomes the plain shapes PowerPoint drew for it, and animations, transitions, hyperlinks, effects on
text and text written top to bottom are dropped. Pictures are PNG, JPEG or WebP; other formats are listed. The warnings
of `check` on the written deck are listed after them, and the command fails if the deck has errors.

`import --tidy` writes the deck as a person would write it rather than as a copy to the pixel. Every drawing that
would be a `poly` (a group kept whole as a drawing, a free-form outline that is not a box or an ellipse, the rules in
a drawing) is drawn once as a transparent PNG at twice its size in `media/drawing-SLIDE-N.png` and written as an
`image`; drawings alike share one file. Positions, sizes, gaps, paddings, radii and font sizes are whole pixels, and the
insets PowerPoint gives every text box are folded into the box, so the text is where it was and no `padding` is written.
The rows and columns accept a shape that lands up to 12 pixels (of a slide 1920 wide) from where it was, edges within 2
pixels are one edge, and a box holds a shape that lies mostly on it.

The structure is the one a careful author would write:

- The `deck` line of the brand says the font, size, colour and line height most of the deck's letters have, and a text
  writes only what differs from it.
- A box with others on it is one `column` with its own `fill`, `stroke` and `radius`, its `padding` and the `align` of
  what it holds, not a `stack` of a `rect` and a `column`. A text in a taller box that centres it or sets it at the
  bottom is the text alone, where its words are. A turned group of one shape is that shape, turned.
- What stays out of the flow with `at` hangs from the slide, or from the smallest box it lies in (or, failing that, on
  most of), and is written where the order of drawing is kept. Texts stay in the flow before a shape that is only
  decoration does.
- A text, a row or a column that sits some pixels in from the edge of the column it is in keeps that distance in its
  own `padding`, not in a box around it; one centred is centred by its row or column.
- Boxes that are the same thing, with the same shapes inside laid out the same way, are written with the same
  paddings, gaps and sizes where these differ by up to 2 pixels; rows of such boxes of one size, with one gap between
  the rows and one between the boxes, are a `grid`.

Each slide is also scored, as `score` does, against the exact copy of the same slide: an arrangement with more texts
over texts, texts off the slide, or texts that do not stand out (by the score or as warnings), or that drawn small does
not look like the exact copy, is dropped for a tighter one, and where none is as good the exact copy's slide is written
as it is; of those that pass, the one that needs fewest `at` is kept.

`build` and `png` write nothing while the deck has errors, and end with a failure, as `check` does: a slide in error
would be missing. `check --json` prints `{"slides": 3, "diagnostics": [{"line": 4, "message": "…", "warning":
true, "code": "  text \"Hi\" colour ink"}]}`: `code` is the line the message is about, in the deck or in the library
the message names; without `--json` it follows the message, after its number. `check` reports every mistake of a deck
in one run, one for each line (the first of a line, when a line has several), so a slide with three wrong lines shows
three messages, and the slide is left out all the same. A mistake does not echo: a definition, a variable or a table
left out for an error is reported once, and its uses say nothing more; the lines under a line that does
not read are not read, and a table whose rows do not match its columns is reported on its first wrong row. `png` draws each slide as the editor shows it, with the same fonts on every machine; `--scale 0.5` makes
them half the page's size, `--slide 2` draws the second one only. An agent that writes a deck checks it with these two
and looks at the pictures.

## Elements

| element | what it is |
|---|---|
| `slide` | a page: a column as large as the page |
| `column` | children one under the other |
| `row` | children side by side |
| `stack` | children on top of each other; each one sits where its `place` says |
| `grid` | `grid 3` or `grid [2, 1, 1]`: columns, equal or by weight; children fill them in order |
| `list` | children one under the other, each after a marker (`marker`); a list inside a list sits one step in, without a marker of its own |
| `table` | `table [2, 1, 1]`: columns by weight; each `row` inside is a row whose children are its cells, lined up with the cells of the other rows; anything else (a `line`) spans the table |
| `plot` | a stack with data coordinates (`xrange`, `yrange`): inside it `at` takes data values and `poly` takes data points |
| `text` | `text "…"`: a paragraph; `*word*` takes the accent colour, `**word**` is bold; `span` lines inside add styled pieces |
| `span` | `span "…"` inside a text: a piece with its own text style |
| `rect` | a rectangle |
| `ellipse` | an ellipse filling its box |
| `line` | a straight rule across its box, horizontal or vertical by its shape |
| `poly` | `poly [[x, y], …]`: a line through points, 0,0 top left to 1,1 bottom right of its box (data values in a plot) |
| `arc` | a wedge, or with `thick` a ring, from `from` to `to` degrees clockwise from the top |
| `space` | empty space that grows |
| `notes` | `notes "…"` inside a slide: what the speaker says over it, shown in the presenter view and in the PDF with notes, never on the slide; several are paragraphs in order |
| `image` | `image "photo.jpg"`: a PNG, JPEG or WebP file next to the deck; without both `w` and `h` it keeps its proportions |

## Properties

| property | values | on | what it does |
|---|---|---|---|
| `font` | "Inter" \| "Archivo" \| "Space Grotesk" \| "Fraunces" \| "Instrument Serif" \| "JetBrains Mono" \| a family brought with `use "font.ttf"` | every element, deck | typeface |
| `size` | number | every element, deck | text size in pixels |
| `weight` | regular \| medium \| semibold \| bold \| extrabold \| black \| 100…900 | every element, deck | text weight |
| `color` | colour | every element, deck | text colour; also the default colour of lines and polys |
| `italic` |  | every element, deck | italic text |
| `figures` | lining \| oldstyle \| tabular | every element, deck | the shape of the digits: as tall as capitals, old-style, or as tall and all as wide, to line up in columns |
| `balance` |  | every element, deck | lines of even length, so a title does not end on a lone word |
| `strike` | [colour] \| none | every element, deck | a line through the words, in the text colour or the one given; none takes it off a span |
| `underline` | [colour] \| none | every element, deck | a line under the words, in the text colour or the one given; none takes it off a span |
| `upper` |  | every element, deck | capital letters |
| `leading` | number | every element, deck | line height as a multiple of the size (1.25) |
| `tracking` | number | every element, deck | letter spacing in em |
| `w` | pixels \| percentage \| auto | every element | width |
| `h` | pixels \| percentage \| auto | every element | height |
| `min_w` | pixels \| percentage | every element | smallest width |
| `max_w` | pixels \| percentage | every element | largest width |
| `min_h` | pixels \| percentage | every element | smallest height |
| `max_h` | pixels \| percentage | every element | largest height |
| `grow` | number | every element | share of the free space along the parent, by weight |
| `shrink` | number | every element | how much it gives up when space is short (1; 0 never) |
| `ratio` | number | every element | width divided by height |
| `scale` | number | column, row, stack, grid, list, table, plot, text, rect, ellipse, line, poly, arc, image | draws it and all it holds this many times as large, from its top left corner; the layout sees the scaled size |
| `padding` | 1 to 4 numbers, as in CSS | every element | space inside the edge |
| `at` | x y [x2 y2] | every element | out of the flow, from the parent's top left corner; in a plot, at a data point, or with two points the box between them (where the two share an x or a y, `w` or `h` and `place` give that side) |
| `place` | left \| center \| right \| top \| middle \| bottom \| top_left \| top_right \| bottom_left \| bottom_right \| stretch | every element | where it sits in its parent: across a column or down a row, anywhere in a stack (the axis it does not name follows the stack), around its point in a plot |
| `gap` | number [number] | slide, column, row, stack, grid, plot, list, table | space between children (between rows, between columns; in a list, between items and between marker and item) |
| `align` | left \| center \| right \| stretch \| between \| around \| evenly | slide, column, row, stack, grid, plot, table, text | how the children are arranged across the width; on a table or one of its rows, the cells in their columns; on a text, its lines |
| `valign` | top \| middle \| bottom \| stretch \| between \| around \| evenly | slide, column, row, stack, grid, plot, table | how the children are arranged down the height; on a table or one of its rows, the cells in their row |
| `flow` | across \| down | grid | the order a grid fills its cells: along each row (across, the default) or down each column |
| `fill` | colour \| gradient(…) \| radial(…) \| none | every element, deck | the inside |
| `stroke` | colour or gradient [width] \| none | every element | the outline (width 2); none takes it off |
| `dash` | length [gap] | every element | the stroke in dashes with round ends, each as long as the length, the gap between them as long as the gap (the length); `dash 0 10` draws dots |
| `radius` | 1 to 4 numbers, as in CSS | every element | rounded corners: all, or top left, top right, bottom right, bottom left; on an arc with `thick`, round ends |
| `opacity` | 0…1 | every element | transparency of the element and what it holds |
| `shadow` | blur [offset] [colour] | every element | a soft shadow below; on a line, poly, arc or ellipse it follows the shape, and with offset 0 it is a glow |
| `rotate` | degrees | every element | turns it around its centre; drawing only, the layout does not see it |
| `clip` |  | slide, column, row, stack, grid, plot, list, table | cuts what it holds to its rounded box |
| `page` | width height | deck | page size in pixels (1920 1080) |
| `accent` | colour | every element, deck | the colour of *emphasis* inside; on the deck line, also the value of `accent` |
| `smooth` |  | poly | a curve through the points |
| `closed` |  | poly | back to the first point, filled |
| `area` |  | poly | filled down to the bottom of its box |
| `from` | degrees | arc | start angle, clockwise from the top (0) |
| `to` | degrees | arc | end angle (360) |
| `thick` | number | arc | ring width; without it a wedge |
| `fit` | cover \| contain | image | cover fills the box and cuts what is beyond it; contain shows all of it (cover) |
| `marker` | "text" \| number \| none [colour] | list | what comes before each item: a text such as "•" (the default) or "→", `number` for 1. 2. 3., or none; in the text colour or the one given |
| `xrange` | min max | plot | data values at the left and right edges |
| `yrange` | min max | plot | data values at the bottom and top edges |
