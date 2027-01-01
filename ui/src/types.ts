// The shapes of the compiler's answers to the editor, as `src/api.rs` writes them.

export type Rect = [x: number, y: number, w: number, h: number];

/** An element one can pick on a slide: the deck line it comes from, its box, the one it sits in. */
export interface Box {
  line: number;
  kind: string;
  box: Rect;
  parent: number | null;
}

/** A text on a slide, with its words as drawn, to edit it with a double click. */
export interface TextBox {
  line: number;
  box: Rect;
  text: string;
}

export interface Page {
  svg: string;
  /** The deck line of the slide, or of the call of the definition that makes it. */
  line: number | null;
  notes: string[];
  boxes: Box[];
  texts: TextBox[];
  /** Left out for an error: the editor draws it as it last was, or blank. */
  broken: boolean;
}

export interface Diagnostic {
  line: number;
  message: string;
  warning: boolean;
}

export interface Def {
  name: string;
  params: { name: string; default: boolean }[];
  /** Empty for the deck itself. */
  file: string;
  line: number;
  /** It places the lines written under its call. */
  content: boolean;
  /** It makes a slide. */
  slide: boolean;
}

export interface Compiled {
  width: number | null;
  height: number | null;
  pages: Page[];
  diagnostics: Diagnostic[];
  defs: Def[];
  palette: { name: string; color: string }[];
}

export interface ElementDef {
  name: string;
  args: number;
  holds: boolean;
  doc: string;
}

export interface PropDef {
  name: string;
  min: number;
  max: number;
  group: "text" | "size" | "arrange" | "paint" | "deck" | "poly" | "arc" | "plot" | "image" | "list";
  on: string[];
  values: string;
  doc: string;
}

export interface Language {
  elements: ElementDef[];
  props: PropDef[];
  fonts: string[];
  version: string;
}

export interface Inspected {
  head: string;
  args: { name: string | null; text: string }[];
  props: [name: string, text: string][];
}

/** A rule of the layout that puts a dragged element where it was let go: what it writes, the element's line in it, the
 * change in words, and whether it lands the element there. */
export interface Fitted {
  source: string;
  line: number;
  says: string;
  landed: boolean;
}

/** A source after a change, and the line to pick in it. */
export interface Edited {
  source: string;
  line: number;
}

export type Change =
  | { op: "set_prop"; line: number; name: string; value: string | null }
  | { op: "set_arg"; line: number; index: number; name: string | null; value: string; params: string[] }
  | { op: "set_text"; line: number; shown: string; text: string }
  | { op: "set_notes"; line: number; text: string }
  | { op: "delete"; line: number }
  | { op: "duplicate"; line: number }
  | { op: "move"; line: number; steps: number }
  | { op: "insert"; line: number | null; inside: boolean; snippet: string }
  | { op: "relocate"; line: number; target: number; spot: "before" | "after" | "inside" };
