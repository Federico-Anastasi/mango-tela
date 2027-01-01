// Which element of a slide is under the pointer, and the elements around it.

import type { Box, Rect } from "./types";

/**
 * The element under a point, in slide pixels. The boxes come outermost first and in the order they are drawn, so the
 * last one that holds the point is the innermost one on top.
 */
export function pick(boxes: Box[], x: number, y: number): number | null {
  for (let i = boxes.length - 1; i >= 0; i--) {
    const [bx, by, bw, bh] = boxes[i]?.box ?? [0, 0, 0, 0];
    if (bw >= 1 && bh >= 1 && x >= bx && x <= bx + bw && y >= by && y <= by + bh) return i;
  }
  return null;
}

/** The element and those it sits in, outermost first. */
export function ancestors(boxes: Box[], i: number): number[] {
  const out: number[] = [];
  let at: number | null = i;
  while (at !== null) {
    out.unshift(at);
    at = boxes[at]?.parent ?? null;
  }
  return out;
}

/** The elements written on the same line: the turns of a loop, or the uses of a line in a definition. */
export function sameLine(boxes: Box[], line: number): number[] {
  return boxes.flatMap((b, i) => (b.line === line ? [i] : []));
}

/**
 * The size that brings an edge to the pointer. `rate` is how far the edge goes for each pixel of size: 1 when the
 * element grows from where it starts, ½ when it grows on both sides, as when its parent centres it.
 */
export function sizeFor(start: number, moved: number, rate: number): number {
  return Math.max(1, Math.round(start + moved / rate));
}

/** How far an edge went for each pixel of size in one try; the rate known so far when the try says nothing. */
export function rateOf(sizeChange: number, edgeChange: number, known: number): number {
  if (Math.abs(sizeChange) < 4 || Math.abs(edgeChange) < 1) return known;
  return Math.min(1.5, Math.max(0.3, edgeChange / sizeChange));
}

/** A width and a height in the proportion of the start, following the side that changed more. */
export function proportional([w0, h0]: [number, number], [w, h]: [number, number]): [number, number] {
  return Math.abs(w / w0 - 1) >= Math.abs(h / h0 - 1) ? [w, Math.max(1, Math.round((w * h0) / w0))] : [Math.max(1, Math.round((h * w0) / h0)), h];
}

/**
 * What the handles of an element write. A call or a stack of drawn shapes is a picture made with fixed numbers: it is
 * scaled, with all it holds. A text gets its width and breaks its lines; a photo keeps its proportions.
 */
export function sizing(boxes: Box[], i: number, call: boolean): "scale" | "width" | "picture" | "size" {
  const kind = boxes[i]?.kind;
  if (call) return "scale";
  if (kind === "text") return "width";
  if (kind === "image") return "picture";
  const inside = boxes.filter((_, j) => j !== i && ancestors(boxes, j).includes(i));
  if (kind === "stack" && inside.length > 0 && inside.every((b) => SHAPES.has(b.kind))) return "scale";
  return "size";
}

const SHAPES = new Set(["rect", "ellipse", "line", "poly", "arc", "stack"]);

/** The scale that makes a width `from` into `to`, from the scale written now, in hundredths. */
export function scaled(now: number, from: number, to: number): number {
  return Math.max(0.01, Math.round((now * to * 100) / from) / 100);
}

/** The line that `line` is written under, by its indent; `null` at the top level. */
export function writtenUnder(source: string, line: number): number | null {
  const lines = source.split("\n");
  const indent = (l: string) => l.length - l.trimStart().length;
  const own = indent(lines[line - 1] ?? "");
  for (let i = line - 2; i >= 0; i--) {
    const l = lines[i] ?? "";
    if (l.trim() === "" || l.trim().startsWith("//")) continue;
    if (indent(l) < own) return i + 1;
  }
  return null;
}

/**
 * The guide a moving edge meets: of the lines within `reach` of one of `edges`, the nearest. `at` are all the lines
 * the edges then lie on, to be drawn.
 */
export function snap(edges: number[], lines: number[], reach: number): { delta: number; at: number[] } {
  let delta: number | null = null;
  for (const e of edges) for (const l of lines) if (Math.abs(l - e) <= reach && (delta === null || Math.abs(l - e) < Math.abs(delta))) delta = l - e;
  if (delta === null) return { delta: 0, at: [] };
  const d = delta;
  return { delta: d, at: [...new Set(lines.filter((l) => edges.some((e) => Math.abs(l - (e + d)) < 0.5)))] };
}

/** The lines an element moving or sizing can meet: the slide's edges and middle, and the edges and middles of every
 * element that is not it or inside it. */
export function guides(boxes: Box[], moving: number): { xs: number[]; ys: number[] } {
  const [, , W, H] = boxes[0]?.box ?? [0, 0, 0, 0];
  const xs = [0, W / 2, W];
  const ys = [0, H / 2, H];
  boxes.forEach((b, i) => {
    if (i === 0 || ancestors(boxes, i).includes(moving)) return;
    const [x, y, w, h] = b.box;
    xs.push(x, x + w / 2, x + w);
    ys.push(y, y + h / 2, y + h);
  });
  return { xs: [...new Set(xs)], ys: [...new Set(ys)] };
}

/** The spaces between the children of a container, along its direction, each as a box to drag. */
export function gaps(boxes: Box[], c: number): Rect[] {
  const box = boxes[c];
  if (!box || !["column", "row", "slide", "list"].includes(box.kind)) return [];
  const across = box.kind === "row";
  const kids = boxes.filter((b) => b.parent === c && b.box[2] >= 1 && b.box[3] >= 1);
  const [cx, cy, cw, ch] = box.box;
  return kids.slice(1).flatMap((next, k) => {
    const prev = kids[k];
    if (!prev) return [];
    const end = across ? prev.box[0] + prev.box[2] : prev.box[1] + prev.box[3];
    const start = across ? next.box[0] : next.box[1];
    if (start - end < 1) return [];
    return [across ? ([end, cy, start - end, ch] as Rect) : ([cx, end, cw, start - end] as Rect)];
  });
}

/** The four sides of a padding written on a line of code, from one to four numbers as in CSS; none written is zero, and
 * `null` is a padding that is not plain numbers. */
export function paddingOf(code: string): number[] | null {
  const n = numbersOf(code, "padding");
  if (!n) return /\bpadding\b/.test(code.replace(/"[^"]*"/g, "")) ? null : [0, 0, 0, 0];
  const [a = 0, b = a, c = a, d = b] = n;
  return [a, b, c, d];
}

/** The gap written on a line of code: none written is zero, and `null` is a gap that is not a plain number. */
export function gapOf(code: string): number | null {
  const n = numbersOf(code, "gap");
  if (!n) return /\bgap\b/.test(code.replace(/"[^"]*"/g, "")) ? null : 0;
  return n[0] ?? 0;
}

/** The numbers written after a property on a line of code, when they are plain numbers; `null` otherwise. */
export function numbersOf(code: string, name: string): number[] | null {
  const plain = code.replace(/"(?:[^"\\]|\\.)*"/g, '""').replace(/\/\/.*$/, "");
  const words = plain.trim().split(/\s+/);
  const at = words.indexOf(name, 1);
  if (at < 0) return null;
  const out: number[] = [];
  for (const w of words.slice(at + 1)) {
    if (!/^-?\d+(\.\d+)?$/.test(w)) break;
    out.push(Number(w));
  }
  return out.length ? out : null;
}
