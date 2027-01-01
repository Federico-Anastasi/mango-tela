# Mango Tela

Tela, a language for slides, with its compiler and its editor. A deck is a `.tela` text file; the compiler lays it
out and writes SVG pages for the editor, and PDF, PowerPoint or PNG files. The language is described in `docs/TELA.md`.

## Layout

| path | what it is |
|---|---|
| `src/syntax.rs`, `src/syntax/lex.rs` | lines, indentation and tokens to statements; `lex.rs` turns one line into tokens |
| `src/props.rs` | the one table of elements and properties: parser, evaluator, error messages and `tela reference` read it |
| `src/eval.rs`, `src/eval/` | statements to elements: variables, tables, loops, definitions, `use`, `content`, plots; `expr.rs` the expressions and built-in functions, `style.rs` the properties applied to an element |
| `src/layout.rs`, `src/layout/paint.rs` | elements to a tree of positioned shapes and glyphs, each node with the lines it comes from (Taffy for boxes, cosmic-text for text); `paint.rs` draws a laid-out element: shapes, text, shadows, colours |
| `src/svg.rs`, `src/pdf.rs` | the same tree of shapes as SVG (editor) and PDF (krilla) |
| `src/pptx.rs`, `src/pptx/` | the same tree of shapes as a PowerPoint file (`tela build -o x.pptx`, the editor's Export): editable shapes, text frames with Tela's line breaks, real lists and tables, pictures, notes, the fonts embedded (`embed.rs`) |
| `src/import/` | `tela import`: `read.rs` turns a .pptx (zip, XML, theme, inheritance) into pixels and resolved values; `flow.rs` finds the rows, columns and boxes in their positions; `emit.rs` writes the brand library and the deck in that flow, compiles each slide to check every shape lands where it was, and leaves with `at` what does not; with `--tidy` (`tidy.rs` rounds the numbers, folds text insets into the box, turns a group of one shape into the shape and finds the text style the deck line sets) `emit.rs` draws each drawing once as a transparent PNG, accepts a looser arrangement, writes a box that holds others as one `column`, and keeps it only if the score finds no more faults than the exact one; `flow.rs` then hangs what is left with `at` from the slide or the box it lies in, writes boxes that are alike with the same numbers and turns rows of them into a `grid` |
| `src/png.rs` | a page as PNG: the editor's SVG drawn by resvg with the compiler's fonts; `sheet` puts every page on one picture (`tela png --sheet`) |
| `src/api.rs` | what the editor and the commands ask of the compiler, answered as JSON (compile, check, score, fit, edit, language, PDF, PowerPoint): the one place the server, the command line, `tela mcp` and the WebAssembly module take their answers from |
| `src/serve.rs` | the editor's server (feature `serve`): decks of a folder in memory, kept current by a file watcher; compiles, rewrites and saves for the page |
| `wasm/` | the compiler as a WebAssembly module with a C interface (a workspace crate, no wasm-bindgen): the folder's files are put in memory with `tela_set_file`, each call takes UTF-8 or bytes and leaves its answer in an output buffer; the same answers as `src/api.rs` gives the server |
| `src/edit.rs` | the editor's gestures as changes to the source: properties, texts, notes, inserting, deleting, copying, moving |
| `src/score.rs` | `tela score`: how well a deck is made, measured on the laid-out pages: words over words, contrast read from the pixels behind each line, and what is almost but not quite in order (edges, gaps, sizes, colours, the same element from slide to slide); `score/grade.rs` turns them into a grade from 0 to 1 against designers' decks, whose ranges are in `score/designers.json` (`tela score --learn`) |
| `src/mcp.rs` | `tela mcp` (feature `mcp`, which carries `look`): the five tools `tela_check`, `tela_score`, `tela_render`, `tela_build` and `tela_reference` over the Model Context Protocol, on stdio or streamable HTTP (`--http ADDR`, `--token`), with rmcp; stateless, all in memory; for a client that shows apps also `tela_edit`, the editor in the conversation (resource `ui://tela/editor`: `ui/` built as one page by `build.rs`, with the WebAssembly module written into it); `docs/MCP.md` says how to connect it |
| `src/fit.rs` | the rule of the layout that puts a dragged element where it was let go: tries the changes, lays each out, ranks them (landing where it was let go first, then the rest of the slide still, then lined up with the others) |
| `ui/src/tela-wasm.ts` | loads the module and offers the calls of `ui/src/api.ts` as methods, with no server; `tela-wasm.test.ts` compares its answers with the native compiler's on the examples |
| `ui/src/api.ts`, `ui/src/chat.ts` | what the editor asks and who answers: the server of `tela serve`, or in a chat (`chat.ts`, entry `chat.tsx`, page `chat.html`) the module in the page, with the MCP Apps messages to the host: the deck from the tool call, the changes back to the model, downloads, full screen |
| `ui/` | the editor's page, in Solid and TypeScript: `build.rs` builds it with bun and puts it inside the executable; `components/Canvas.tsx` the slide and its gestures, `components/Writer.tsx` writing a text in place |
| `suite/` | the colours, typefaces and marks shared by the Mango apps, the same in every one |
| `fonts/` | the fonts built into the executable, with their licences |
| `examples/` | four decks, each on its own library (`*-brand.tela`), with their data and photos (CC0, in `photos/`) |
| `skills/tela/SKILL.md` | the skill that teaches an agent to make slides in Tela: plan, defaults to avoid, check, look |
| `tests/examples.rs`, `tests/expected/` | every example compiles without a problem and draws the pages in `tests/expected/` |
| `tests/guide.rs` | every example in `docs/TELA.md` compiles |
| `tests/pptx.rs` | the PowerPoint writer: the package, the shapes, texts, lists, tables and notes it writes for each example |
| `tests/import.rs`, `tests/pptx/` | the importer on small hand-written packages and on two foreign decks (python-pptx and PowerPoint, with the scripts that make them) |
| `tests/mcp.rs` | `tela mcp` as a client uses it: the handshake, each tool's result and the HTTP path with its token |
| `tests/cli.rs` | the command line as an agent uses it: exit codes, `check --json`, `png` |

## Commands

```
cargo test
cargo clippy --release
cargo build --release                 # builds ui/ too, and for `tela mcp` the module; it needs bun and the wasm32 target
cargo build --release --no-default-features   # tela without `png`, `serve`, `build` and `mcp`: it checks and scores, and shows nothing
cargo build --profile wasm -p tela-wasm --target wasm32-unknown-unknown
                                      # the module: target/wasm32-unknown-unknown/wasm/tela_wasm.wasm; needs no bun
(cd ui && bun run check && bun test src)   # tela-wasm.test.ts needs the module and `cargo build --release` built first
target/release/tela serve examples --port 7319
target/release/tela check examples/ruta-seed.tela
target/release/tela build examples/ruta-seed.tela -o ruta.pdf --notes
target/release/tela png examples/ruta-seed.tela -o shots --scale 0.5
target/release/tela reference
target/release/tela mcp                                   # stdio, started by an MCP client
target/release/tela mcp --http 127.0.0.1:7330 --token SECRET   # http://127.0.0.1:7330/mcp/SECRET
```

On Windows a running `tela serve` locks the executable: stop it before building.

## Rules for this repository

- A property or element is added in `src/props.rs` first; then `docs/TELA.md` is regenerated: the written part,
  then the output of `tela reference`.
- What the preview shows and what the PDF shows come from the same tree of shapes; a new shape is added to both
  writers in the same change.
- A change that affects drawing is checked by looking at the slides, in the editor and in the PDF, not only by tests;
  once they look right, `TELA_WRITE_EXPECTED=1 cargo test --test examples` writes the new expected pages.
- Examples use invented companies and data.
