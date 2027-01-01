// The gestures shared by the tools, the slides on the left, the slide in the middle and the keyboard. Each one is a
// change to the source, made by the server (`src/edit.rs`).

import { backend } from "./api";
import { editor } from "./store";
import type { Def } from "./types";

/** What each tool writes, indented from 0. */
export const SNIPPETS = {
  text: 'text "New text"',
  rect: "rect w 320 h 200 fill accent",
  ellipse: "ellipse w 200 h 200 fill accent",
  line: "line w 400 stroke accent 4",
  row: 'row gap 32\n  text "One"\n  text "Two"',
  column: 'column gap 24\n  text "One"\n  text "Two"',
  stack: 'stack w 480 h 320 fill accent radius 16\n  text "On top" place center',
  grid: 'grid 3 gap 24\n  text "One"\n  text "Two"\n  text "Three"',
} as const;

const CONTAINERS = new Set(["slide", "column", "row", "stack", "grid", "plot", "list", "table"]);

/** A value to start a call with: words in quotes, whatever the definition then makes of them. */
const placeholder = (name: string) => `"${name[0]?.toUpperCase() ?? ""}${name.slice(1).replace(/_/g, " ")}"`;

export function callSnippet(d: Def): string {
  return [d.name, ...d.params.filter((p) => !p.default).map((p) => placeholder(p.name))].join(" ");
}

/** The first line of a snippet placed out of the flow, its top left corner at a point of the slide. */
const placed = (snippet: string, [x, y]: [number, number]) => {
  const [first = "", ...rest] = snippet.split("\n");
  return [`${first} at ${Math.round(x)} ${Math.round(y)}`, ...rest].join("\n");
};

/**
 * Writes an element where a person expects it. With a container picked, at the end of its flow; with another element
 * picked, after it. With nothing picked, or the slide, it lands free on the slide, placed with `at`, so it upsets
 * nothing and can be dragged: where an image is dropped (`at`), or in the middle of the slide.
 */
export async function insert(snippet: string, at?: [number, number]): Promise<boolean> {
  const page = editor.page();
  const sel = editor.selected();
  const box = sel === null ? null : page?.boxes[sel];
  if (box && box.parent !== null && !at) {
    const call = editor.defOf(box.line);
    const holds = call ? call.content : CONTAINERS.has(box.kind) && editor.headOf(box.line) === box.kind;
    return editor.apply({ op: "insert", line: box.line, inside: holds, snippet });
  }
  const slideLine = page?.line ?? null;
  if (slideLine === null) return editor.apply({ op: "insert", line: null, inside: false, snippet: `slide\n${indent(snippet)}` });
  const call = editor.defOf(slideLine);
  if (call && !call.content) {
    editor.say(`This slide is made by \`${call.name}\`, which takes nothing under its call: pick an element on it first.`);
    return false;
  }
  const W = editor.compiled()?.width ?? 1920;
  const H = editor.compiled()?.height ?? 1080;
  return editor.apply({ op: "insert", line: slideLine, inside: true, snippet: placed(snippet, at ?? [W / 2 - 200, H / 2 - 100]) });
}

const indent = (s: string) =>
  s
    .split("\n")
    .map((l) => `  ${l}`)
    .join("\n");

/** A new slide after the one shown, laid out like it: the same slide line, or the same kind of slide. */
export async function newSlide(kind?: Def) {
  const after = editor.page()?.line ?? null;
  let snippet = 'slide\n  text "New slide"';
  if (kind) snippet = callSnippet(kind);
  else if (after !== null && editor.headOf(after) === "slide") {
    const own = editor.lineText(after).trim() || "slide";
    snippet = `${own.replace(/\s*\/\/.*$/, "")}\n  text "New slide"`;
  }
  await editor.apply({ op: "insert", line: after, inside: false, snippet });
}

/** A gesture on a whole slide: the slide it leaves in view is shown, with nothing picked on it. */
export async function slideGesture(i: number, op: "duplicate" | "delete" | "up" | "down") {
  const line = editor.compiled()?.pages[i]?.line;
  if (line === null || line === undefined) return;
  const c = op === "duplicate" || op === "delete" ? { op, line } : { op: "move" as const, line, steps: op === "up" ? -1 : 1 };
  if (await editor.apply(c)) editor.pickLine(null);
}

export async function moveSlide(from: number, to: number) {
  const line = editor.compiled()?.pages[from]?.line;
  if (line === null || line === undefined || from === to) return;
  if (await editor.apply({ op: "move", line, steps: to - from })) editor.pickLine(null);
}

export async function elementGesture(op: "duplicate" | "delete" | "up" | "down") {
  const sel = editor.selected();
  const box = sel === null ? null : editor.page()?.boxes[sel];
  if (!box || box.parent === null) return;
  if (op === "up" || op === "down") await editor.apply({ op: "move", line: box.line, steps: op === "up" ? -1 : 1 });
  else await editor.apply({ op, line: box.line });
}

/** Keeps the images next to the deck, in its `photos` folder, and writes each one where `insert` writes: dropped on the
 * slide, where it was dropped, each a little lower and to the right of the one before. */
export async function addImages(files: File[], at?: [number, number]) {
  const deck = editor.path();
  if (deck === null) return;
  const dir = deck.includes("/") ? deck.slice(0, deck.lastIndexOf("/") + 1) : "";
  for (const f of files.filter((f) => /\.(png|jpe?g|webp)$/i.test(f.name))) {
    const name = f.name.replace(/[^A-Za-z0-9._-]+/g, "-");
    try {
      const kept = await backend.upload(`${dir}photos/${name}`, f);
      await insert(`image "${kept.slice(dir.length)}" w 640`, at);
      if (at) at = [at[0] + 40, at[1] + 40];
    } catch (e) {
      editor.say(`"${f.name}" was not kept: ${(e as Error).message}`);
    }
  }
}

/** A text as one writes it in quotes, the way the server writes it back (`requote` in `src/edit.rs`). */
export const quoted = (words: string) => `"${words.replace(/"/g, '\\"').replace(/\n/g, "\\n")}"`;

/** The words of a text in quotes as one edits them, when it is plain words; null when it takes values in braces. */
export function unquoted(literal: string): string | null {
  if (!/^".*"$/s.test(literal) || /(^|[^\\])\{/.test(literal)) return null;
  return literal.slice(1, -1).replace(/\\"/g, '"').replace(/\\n/g, "\n");
}
