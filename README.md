<p align="center">
  <img src="docs/images/banner.png" alt="mango tela: a slide language for AI agents" width="100%">
</p>

<p align="center">
  <a href="LICENSE-MIT"><img alt="License: MIT or Apache-2.0" src="https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-blue"></a>
  <a href="https://github.com/Federico-Anastasi/mango-tela/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Federico-Anastasi/mango-tela?label=release&color=8F63F5"></a>
  <img alt="One executable, written in Rust" src="https://img.shields.io/badge/one%20executable-Rust-dea584">
  <img alt="Output: PDF, PowerPoint, PNG" src="https://img.shields.io/badge/output-PDF%20%C2%B7%20PowerPoint%20%C2%B7%20PNG-5A2FC9">
  <a href="docs/MCP.md"><img alt="MCP server" src="https://img.shields.io/badge/MCP-server-1f1f2e"></a>
</p>

<p align="center">
  <b>A slide language designed for AI agents. The agent writes text and the compiler turns it into slides. When something is wrong, it says what and on which line.</b>
</p>

<p align="center">
  <a href="#what-it-is">What it is</a> ·
  <a href="#for-agents-and-models">For agents and models</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#install">Install</a> ·
  <a href="#use">Use</a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="#license">License</a>
</p>

## What it is

Tela is a language for slides designed for AI agents: one element per line, children indented under their parent. The
idea is to make an agent's work simpler: it writes a short text instead of placing shapes by coordinates, and corrects
it from what the compiler says, without having to see the slides. The goal is decks as good as those made with the
usual tools, or better, with less work.

```
use "brand.tela"

slide padding 120 gap 32
  text "Q3 was our *best quarter* yet." size 76 weight bold
  row gap 24 grow 1
    rect grow 2 fill #DDD8CE radius 12
    rect grow 1 fill accent radius 12
```

The compiler lays the slides out in rows, columns and grids, measures and breaks the text, and writes PDF, PowerPoint
with editable shapes and the fonts embedded, or PNG. It does not only draw: `tela check` names text that spills out of
its box, elements past the slide's margins, a title that ends on one word, text with too little contrast, each with
its line of code, and `tela score` grades every slide on what is almost but not quite in order.

There is also a visual editor, for when a person wants to look at the deck and adjust it by hand.

<p align="center">
  <img src="docs/images/examples.png" alt="Four slides from the example decks: a big figure, a bar chart, a product cover, a colour palette" width="100%">
  <br>
  <sub>Slides from the four example decks in <a href="examples">examples/</a>, each on its own brand library, with invented companies and data.</sub>
</p>

This is a first version, 0.1, a step towards that goal: expect it to change.

## For agents and models

- **`tela mcp`** gives a model the compiler as tools over the Model Context Protocol (check, score, render the slides
  as pictures, build PDF or PowerPoint, the guide), and the editor inside the conversation for a client that shows
  apps. How to connect it: [`docs/MCP.md`](docs/MCP.md).
- **A skill**, [`skills/tela/SKILL.md`](skills/tela/SKILL.md), teaches an agent to plan a deck, write it, check it
  and look at it.
- **Mango Tela 0.1, a small model that writes Tela**: [Ling-3.0-tiny](https://huggingface.co/inclusionAI/Ling-3.0-tiny)
  (7.9B parameters, 1.3B active) trained to write a deck from a brief with the compiler's answers as its guide. The
  weights are on Hugging Face: [Mango-Tela-0.1](https://huggingface.co/federico-anastasi/Mango-Tela-0.1) and
  [Mango-Tela-0.1-GGUF](https://huggingface.co/federico-anastasi/Mango-Tela-0.1-GGUF).
  [Mango Code](https://github.com/Federico-Anastasi/mango-code) runs it on your own computer with the tools it was
  trained with. On 102 briefs it never saw, 62 decks came out with no error, 34 of them with no warning
  either; it often does not know when to stop. It wants a full brief, not a one-line request:
  [an example, with the slides and the code](https://huggingface.co/federico-anastasi/Mango-Tela-0.1-GGUF#an-example).

## Screenshots

<p align="center">
  <img src="docs/images/editor.png" alt="The editor: the slides on the left, a slide with its bar chart picked in the middle, the chart's properties on the right" width="100%">
  <br>
  <sub>The editor, <code>tela serve</code>: the chart is picked, its properties are on the right. Drag an element and Tela writes the change as rows, columns and gaps, not as coordinates.</sub>
</p>

<p align="center">
  <img src="docs/images/code.png" alt="The editor with the code of the deck beside the slide, the line of the picked chart highlighted" width="100%">
  <br>
  <sub>The same deck as code: the line of the element picked on the slide, and the slide of the line the caret is on.</sub>
</p>

## Install

On Windows, download `tela-0.1.0-windows-x64.exe` from the
[latest release](https://github.com/Federico-Anastasi/mango-tela/releases/latest), rename it `tela.exe` and put it
in a folder on your `PATH`. It is one executable with the fonts and the editor inside. On other systems,
[build it from source](#build-from-source).

## Use

```
tela check examples/ruta-seed.tela            # errors and warnings, each with its line
tela score examples/ruta-seed.tela            # a grade per slide, and what cost it
tela build examples/ruta-seed.tela -o ruta.pdf --notes
tela build examples/ruta-seed.tela -o ruta.pptx
tela png examples/ruta-seed.tela -o shots --scale 0.5
tela serve examples --port 7319               # the editor, at http://127.0.0.1:7319
tela import deck.pptx -o imported             # a PowerPoint deck as Tela, with its brand library
tela reference                                # every element and property
```

The whole language, with an example for each part, is in the guide: [`docs/TELA.md`](docs/TELA.md).

## Build from source

It needs [Rust](https://rustup.rs) (edition 2024), [bun](https://bun.sh) for the editor's page, and the WebAssembly
target for the editor inside a conversation:

```
rustup target add wasm32-unknown-unknown
cargo build --release
```

`target/release/tela` is the executable. Without bun and the WebAssembly target,
`cargo build --release --no-default-features` builds a `tela` that checks and scores but shows nothing.

The tests:

```
cargo test
(cd ui && bun run check && bun test src)   # after cargo build --release and the WebAssembly module:
                                           # cargo build --profile wasm -p tela-wasm --target wasm32-unknown-unknown
```

## License

The code is under the MIT license or the Apache License 2.0, at your option ([`LICENSE-MIT`](LICENSE-MIT),
[`LICENSE-APACHE`](LICENSE-APACHE)). The fonts in `fonts/` and `suite/fonts/` are under the SIL Open Font License,
each with its licence beside it; the photos of the examples are in the public domain
([`examples/photos/CREDITS.md`](examples/photos/CREDITS.md)); the editor's icons are from Lucide (ISC,
[`ui/src/ISC-Lucide.txt`](ui/src/ISC-Lucide.txt)). The ranges `tela score` grades against, in
[`src/score/designers.json`](src/score/designers.json), were measured on 44 decks from
[SlidesCarnival](https://www.slidescarnival.com) (CC BY 4.0); no part of those decks is in this repository.
