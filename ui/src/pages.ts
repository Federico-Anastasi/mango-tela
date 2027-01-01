// The slides as the editor shows them: a slide with an error keeps its place, drawn as it last was.

import type { Diagnostic, Page } from "./types";

/**
 * The pages of a new compile, with each slide left out for an error drawn as it was before: found by its place while
 * the deck has as many slides, by its line when slides came or went. Nothing on it can be picked until it is fixed.
 */
export function keepDrawn(before: Page[], now: Page[]): Page[] {
  return now.map((p, i) => {
    if (!p.broken) return p;
    const old = before.length === now.length ? before[i] : before.find((o) => o.line === p.line);
    return old?.svg ? { ...p, svg: old.svg, notes: old.notes } : p;
  });
}

/** The problems of each slide: those on its lines, from its own line to the next slide's. */
export function problemsOf(pages: Page[], diagnostics: Diagnostic[]): Diagnostic[][] {
  return pages.map((p, i) => {
    const from = p.line ?? Infinity;
    const to = pages.slice(i + 1).find((n) => n.line !== null)?.line ?? Infinity;
    return diagnostics.filter((d) => d.line >= from && d.line < to);
  });
}
