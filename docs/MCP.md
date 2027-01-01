# Tela over MCP

`tela mcp` lets a model write slides in Tela and look at them, through the Model Context Protocol. It keeps nothing:
the deck lives in the conversation, and every call carries the deck and the files it reads. Nothing is written to disk.

## The tools

| tool | arguments | returns |
|---|---|---|
| `tela_check` | `deck`, `files`, `files_base64` | the JSON of `tela check --json`: every error and warning with its line and the line of code |
| `tela_score` | `deck`, `files`, `files_base64` | the JSON of `tela score --json`: grade, faults and measures per slide and for the deck |
| `tela_render` | `deck`, `files`, `files_base64`, `slides` (from 1, at most 8; default the first 8), `scale` (default 0.5, at most 2) | one PNG image per slide; nothing while the deck has errors, which come back instead |
| `tela_build` | `deck`, `files`, `files_base64`, `format` (`pdf` or `pptx`), `notes` (PDF with notes) | the file as an embedded resource with its MIME type; nothing while the deck has errors |
| `tela_reference` | `part` (`reference` or `guide`) | the two tables of elements and properties, or the whole language guide |
| `tela_edit` | `deck`, `files`, `files_base64`, `name` (the deck's file name, default `deck`) | opens the editor in the conversation; a short text for the model with the number of slides, errors and warnings |

`deck` is the text of the `.tela` file. `files` maps a path, as the deck writes it, to the text of a library or a CSV; `files_base64` maps a path to a picture or a font file in base64. A call that runs longer than a minute is
given up; over HTTP, a request larger than 25 MB is refused.

## The editor in the conversation

A client that shows apps (the MCP Apps extension, `io.modelcontextprotocol/ui`, as Claude does) also gets `tela_edit`;
a client that says it does not show them gets only the other five tools. `tela_edit` shows the editor of `tela serve`
inside the conversation, with the compiler running in the page as WebAssembly: the person drags elements, writes in
the texts, adds pictures, presents the slides, goes full screen, and exports a PDF or a PowerPoint file, which the
client hands over as a download. Every change reaches the model in its next turn as the files as they now are; a
picture the person adds is named there, since only the editor has it.

The page is the resource `ui://tela/editor`, one HTML document of about 14 MB with the compiler inside, so the editor
needs nothing else once it is open. `tela` is built with it: building needs bun and the Rust target
`wasm32-unknown-unknown` (`rustup target add wasm32-unknown-unknown`).

## Claude Code and other clients that start a program

Add the server as a command that speaks on stdin and stdout:

```
claude mcp add tela -- tela mcp
```

For a desktop client that takes a configuration file, the entry is the same command:

```json
{ "mcpServers": { "tela": { "command": "tela", "args": ["mcp"] } } }
```

## Claude on the web, desktop and phone: a custom connector

A custom connector needs an HTTPS address that Anthropic's servers can reach. Run `tela` on a machine that is reachable
(or behind a reverse proxy that terminates TLS) with a secret in the path:

```
tela mcp --http 0.0.0.0:8080 --token 0123456789abcdef-your-secret
```

The connector's address is then `https://your.host/mcp/0123456789abcdef-your-secret`. The token is at least 16 letters,
digits, `-`, `.`, `_` or `~`; any other path answers 404. Without `--token` the server answers on `/mcp` to requests
for localhost only, so that a web page cannot reach it through the browser. The secret in the address is the only
protection: keep the address private and change the token to revoke it.

The server runs on its own and keeps no session, so any number of copies can sit behind a balancer.
