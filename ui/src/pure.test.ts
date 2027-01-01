import { describe, expect, test } from "bun:test";
import { applies, control } from "./controls";
import { pieces } from "./highlight";
import { ancestors, gapOf, gaps, guides, numbersOf, paddingOf, pick, proportional, rateOf, sameLine, scaled, sizeFor, sizing, snap, writtenUnder } from "./hit";
import { History } from "./history";
import { keepDrawn, problemsOf } from "./pages";
import type { Box, Diagnostic, Page, PropDef } from "./types";

const prop = (name: string, values: string, min = 1, max = 1, on = ["*"]): PropDef => ({ name, values, min, max, on, group: "paint", doc: "" });

describe("history", () => {
  test("a gesture is one step; typing in a run is one step", () => {
    const h = new History();
    h.record({ source: "a", line: null }, false, 0);
    h.record({ source: "ab", line: null }, true, 10);
    h.record({ source: "abc", line: null }, true, 300);
    h.record({ source: "abcd", line: null }, true, 2000);
    expect(h.undo({ source: "abcde", line: null })?.source).toBe("abcd");
    expect(h.undo({ source: "abcd", line: null })?.source).toBe("ab");
    expect(h.undo({ source: "ab", line: null })?.source).toBe("a");
    expect(h.undo({ source: "a", line: null })).toBeNull();
    expect(h.redo({ source: "a", line: null })?.source).toBe("ab");
  });

  test("a new change forgets what was undone", () => {
    const h = new History();
    h.record({ source: "a", line: 1 }, false, 0);
    h.undo({ source: "b", line: 2 });
    h.record({ source: "a", line: 1 }, false, 5);
    expect(h.canRedo).toBe(false);
  });
});

describe("picking on a slide", () => {
  const boxes: Box[] = [
    { line: 1, kind: "slide", box: [0, 0, 1920, 1080], parent: null },
    { line: 2, kind: "row", box: [100, 100, 800, 200], parent: 0 },
    { line: 3, kind: "text", box: [120, 120, 200, 60], parent: 1 },
    { line: 3, kind: "text", box: [400, 120, 200, 60], parent: 1 },
    { line: 5, kind: "space", box: [700, 120, 0, 60], parent: 1 },
  ];
  test("the innermost element under the point", () => {
    expect(pick(boxes, 150, 150)).toBe(2);
    expect(pick(boxes, 350, 150)).toBe(1);
    expect(pick(boxes, 1500, 900)).toBe(0);
    expect(pick(boxes, 700, 150)).toBe(1);
    expect(pick(boxes, 3000, 150)).toBeNull();
  });
  test("the elements around it, and the turns of its loop", () => {
    expect(ancestors(boxes, 3)).toEqual([0, 1, 3]);
    expect(sameLine(boxes, 3)).toEqual([2, 3]);
  });
});

describe("the control of a property", () => {
  test("is read from its values", () => {
    expect(control(prop("italic", "", 0, 0)).kind).toBe("flag");
    expect(control(prop("color", "colour")).kind).toBe("color");
    expect(control(prop("fill", "colour | gradient(…) | radial(…) | none")).kind).toBe("paint");
    expect(control(prop("fit", "cover | contain"))).toEqual({ kind: "choice", options: ["cover", "contain"] });
    expect(control(prop("weight", "regular | medium | semibold | bold | extrabold | black | 100…900"))).toEqual({ kind: "choice", options: ["regular", "medium", "semibold", "bold", "extrabold", "black"] });
    expect(control(prop("size", "number"))).toEqual({ kind: "number", step: 1 });
    expect(control(prop("leading", "number"))).toEqual({ kind: "number", step: 0.05 });
    expect(control(prop("w", "pixels | percentage | auto")).kind).toBe("number");
    expect(control(prop("padding", "1 to 4 numbers, as in CSS", 1, 4)).kind).toBe("text");
    expect(control(prop("font", "\"Inter\" | \"Archivo\"")).kind).toBe("font");
  });
  test("is offered where the property may be written", () => {
    expect(applies(prop("gap", "number", 1, 2, ["row", "column"]), "text", false)).toBe(false);
    expect(applies(prop("gap", "number", 1, 2, ["row", "column"]), "row", false)).toBe(true);
    expect(applies(prop("page", "width height", 2, 2, ["deck"]), "slide", true)).toBe(false);
    expect(applies(prop("fill", "colour", 1, 1, ["*", "deck"]), "text", false)).toBe(true);
  });
});

describe("the colours of the code", () => {
  const els = new Set(["text", "slide"]);
  const props = new Set(["size", "color"]);
  test("a line is cut into what each piece is", () => {
    const p = pieces('  text "a // b" size 24 color #FF6A13 // note', els, props);
    expect(p.map((x) => x.kind)).toEqual(["plain", "element", "plain", "string", "plain", "prop", "plain", "number", "plain", "prop", "plain", "color", "plain", "comment"]);
    expect(p.map((x) => x.text).join("")).toBe('  text "a // b" size 24 color #FF6A13 // note');
  });
  test("a name is an element only where a line starts, and a keyword anywhere", () => {
    expect(pieces("let size = 4", els, props).map((x) => x.kind)).toEqual(["keyword", "plain", "prop", "plain", "number"]);
    expect(pieces('  title "x" text', els, props).at(-1)?.kind).toBe("plain");
  });
});

describe("a slide with an error", () => {
  const page = (line: number, svg: string, broken = false): Page => ({ svg, line, notes: [svg], boxes: [], texts: [], broken });
  test("is drawn as it last was, by its place, while the deck keeps its slides", () => {
    const before = [page(1, "a"), page(5, "b"), page(9, "c")];
    const now = keepDrawn(before, [page(1, "a"), page(6, "", true), page(10, "c")]);
    expect(now.map((p) => [p.svg, p.broken])).toEqual([["a", false], ["b", true], ["c", false]]);
    expect(now[1]?.line).toBe(6);
    expect(keepDrawn(now, [page(1, "a"), page(6, "", true), page(10, "c")])[1]?.svg).toBe("b");
  });
  test("is found by its line when slides come or go, and is blank when it was never drawn", () => {
    const before = [page(1, "a"), page(5, "b")];
    expect(keepDrawn(before, [page(5, "", true)]).map((p) => p.svg)).toEqual(["b"]);
    expect(keepDrawn([], [page(5, "", true)]).map((p) => p.svg)).toEqual([""]);
  });
  test("the problems of a slide are those on its lines", () => {
    const d: Diagnostic[] = [
      { line: 2, message: "x", warning: true },
      { line: 7, message: "y", warning: false },
      { line: 12, message: "z", warning: false },
    ];
    expect(problemsOf([page(1, "a"), page(5, "b"), page(10, "c")], d).map((ps) => ps.map((x) => x.message))).toEqual([["x"], ["y"], ["z"]]);
  });
});

describe("resizing with a handle", () => {
  test("the edge comes to the pointer, also when the element grows on both sides", () => {
    expect(sizeFor(200, 50, 1)).toBe(250);
    expect(sizeFor(200, 50, 0.5)).toBe(300);
    expect(sizeFor(200, -500, 1)).toBe(1);
  });
  test("how far the edge goes is learnt from a try, unless the try says nothing", () => {
    expect(rateOf(100, 50, 1)).toBe(0.5);
    expect(rateOf(100, 100, 0.5)).toBe(1);
    expect(rateOf(2, 1, 0.5)).toBe(0.5);
    expect(rateOf(100, 0, 1)).toBe(1);
  });
  test("with Shift the proportions stay, following the side that changed more", () => {
    expect(proportional([380, 380], [278, 300])).toEqual([278, 278]);
    expect(proportional([400, 200], [420, 260])).toEqual([520, 260]);
  });
});

describe("what the handles write", () => {
  const b = (line: number, kind: string, parent: number | null): Box => ({ line, kind, box: [0, 0, 10, 10], parent });
  const boxes = [b(1, "slide", null), b(2, "stack", 0), b(3, "ellipse", 1), b(4, "arc", 1), b(5, "stack", 0), b(6, "text", 4), b(7, "text", 0), b(8, "image", 0), b(9, "rect", 0)];
  test("a call or a stack of drawn shapes is scaled; a text gets its width; a picture keeps its proportions", () => {
    expect(sizing(boxes, 1, false)).toBe("scale");
    expect(sizing(boxes, 4, false)).toBe("size");
    expect(sizing(boxes, 4, true)).toBe("scale");
    expect(sizing(boxes, 6, false)).toBe("width");
    expect(sizing(boxes, 7, false)).toBe("picture");
    expect(sizing(boxes, 8, false)).toBe("size");
  });
  test("a scale follows the width, in hundredths", () => {
    expect(scaled(1, 200, 130)).toBe(0.65);
    expect(scaled(0.5, 100, 300)).toBe(1.5);
    expect(scaled(1, 100, 0)).toBe(0.01);
  });
});

describe("the source", () => {
  test("the line a line is written under", () => {
    const src = "slide\n  column\n    // a note\n\n    text \"a\"\n  row\n    for i in [1, 2]\n      rect\n";
    expect(writtenUnder(src, 5)).toBe(2);
    expect(writtenUnder(src, 8)).toBe(7);
    expect(writtenUnder(src, 1)).toBeNull();
  });
});

describe("guides", () => {
  test("the nearest line within reach wins, and every line it then meets is shown", () => {
    expect(snap([98, 148, 198], [100, 300], 5)).toEqual({ delta: 2, at: [100] });
    expect(snap([10, 60, 110], [100, 300], 5)).toEqual({ delta: 0, at: [] });
    expect(snap([96, 146, 196], [100, 200], 5)).toEqual({ delta: 4, at: [100, 200] });
  });
  test("the lines are the slide's edges and middle, and the edges and middles of what is not moving", () => {
    const boxes: Box[] = [
      { line: 1, kind: "slide", box: [0, 0, 1000, 600], parent: null },
      { line: 2, kind: "rect", box: [100, 100, 200, 100], parent: 0 },
      { line: 3, kind: "stack", box: [500, 300, 100, 100], parent: 0 },
      { line: 4, kind: "rect", box: [520, 320, 10, 10], parent: 2 },
    ];
    expect(guides(boxes, 2)).toEqual({ xs: [0, 500, 1000, 100, 200, 300], ys: [0, 300, 600, 100, 150, 200] });
  });
});

describe("the flow, by hand", () => {
  test("the spaces between the children of a column or a row", () => {
    const boxes: Box[] = [
      { line: 1, kind: "column", box: [0, 0, 400, 400], parent: null },
      { line: 2, kind: "text", box: [0, 0, 400, 50], parent: 0 },
      { line: 3, kind: "text", box: [0, 80, 400, 50], parent: 0 },
      { line: 4, kind: "text", box: [0, 130, 400, 50], parent: 0 },
    ];
    expect(gaps(boxes, 0)).toEqual([[0, 50, 400, 30]]);
    expect(gaps(boxes, 1)).toEqual([]);
  });
  test("the numbers written after a property", () => {
    expect(numbersOf('slide padding 110 120 gap 24 fill "a gap 3"', "padding")).toEqual([110, 120]);
    expect(numbersOf("column gap 24 // gap 9", "gap")).toEqual([24]);
    expect(numbersOf("column gap (a * 2)", "gap")).toBeNull();
    expect(numbersOf("gap 4", "gap")).toBeNull();
    expect(paddingOf("slide gap 8")).toEqual([0, 0, 0, 0]);
    expect(paddingOf("slide padding 10 20")).toEqual([10, 20, 10, 20]);
    expect(paddingOf("slide padding 10 20 30")).toEqual([10, 20, 30, 20]);
    expect(paddingOf('slide padding (x * 2) fill "padding"')).toBeNull();
    expect(paddingOf('text "padding" size 4')).toEqual([0, 0, 0, 0]);
    expect(gapOf("row padding 4")).toBe(0);
    expect(gapOf("row gap 24 6")).toBe(24);
    expect(gapOf("row gap (a * 2)")).toBeNull();
  });
});
