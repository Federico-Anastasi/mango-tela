// The control that edits a property, read from what the language says its values are.

import type { PropDef } from "./types";

export type Control =
  | { kind: "flag" }
  | { kind: "color" }
  | { kind: "paint" }
  | { kind: "font" }
  | { kind: "choice"; options: string[] }
  | { kind: "number"; step: number }
  | { kind: "text" };

const word = /^[a-z_]+$/;

export function control(p: PropDef): Control {
  if (p.max === 0) return { kind: "flag" };
  if (p.name === "font") return { kind: "font" };
  if (p.values === "colour") return { kind: "color" };
  if (p.values.includes("colour")) return { kind: "paint" };
  if (p.max === 1 && /^(number|degrees|0…1|pixels)/.test(p.values)) {
    return { kind: "number", step: ["leading", "opacity", "ratio", "grow", "shrink"].includes(p.name) ? 0.05 : p.name === "tracking" ? 0.01 : 1 };
  }
  const options = p.values.split("|").map((o) => o.trim());
  const words = options.filter((o) => word.test(o));
  if (p.max === 1 && words.length >= 2 && words.length >= options.length - 1) return { kind: "choice", options: words };
  return { kind: "text" };
}

/** The properties a kind of element shows before any is written, in the order of its panel. */
export const COMMON: Record<string, string[]> = {
  text: ["size", "weight", "color", "font", "align", "leading", "max_w"],
  rect: ["w", "h", "fill", "stroke", "radius"],
  ellipse: ["w", "h", "fill", "stroke"],
  line: ["w", "h", "stroke"],
  arc: ["w", "h", "from", "to", "thick", "fill"],
  poly: ["w", "h", "stroke", "fill"],
  image: ["w", "h", "fit", "radius"],
  slide: ["fill", "padding", "gap", "align", "valign", "color"],
  column: ["gap", "padding", "align", "valign", "fill", "grow"],
  row: ["gap", "padding", "align", "valign", "fill", "grow"],
  stack: ["w", "h", "padding", "fill", "radius"],
  grid: ["gap", "padding", "flow"],
  list: ["gap", "marker", "size"],
  table: ["gap", "align", "valign"],
  plot: ["xrange", "yrange", "padding", "grow"],
};

export const GROUPS: { group: PropDef["group"]; title: string }[] = [
  { group: "text", title: "Text" },
  { group: "size", title: "Size and place" },
  { group: "arrange", title: "Arrange" },
  { group: "paint", title: "Paint" },
  { group: "image", title: "Image" },
  { group: "arc", title: "Arc" },
  { group: "poly", title: "Line through points" },
  { group: "plot", title: "Plot" },
  { group: "list", title: "List" },
];

/** Whether a property may be written on an element of this kind; a definition's call takes any. */
export function applies(p: PropDef, kind: string, call: boolean): boolean {
  if (p.on.includes("deck") && !p.on.includes("*") && !p.on.includes(kind)) return false;
  return call || p.on.includes(kind) || p.on.includes("*");
}
