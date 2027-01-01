// The slide in the middle, as large as fits. Over it, a layer in slide pixels: what the pointer is on, what is
// picked, the problems; the handles that size it; dragging that moves it in the flow; the spaces between and around
// the children of a container, to widen; a double click writes a text in place. Every gesture writes the rules of the
// flow (order, place, gap, padding, size), never a position, except for what is already placed with `at`. An element
// in the flow is moved freely: the server finds the rule that puts it where it is let go (`src/fit.rs`), and the slide
// shows it while the pointer moves.

import { createMemo, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { change, fit } from "../api";
import { addImages, elementGesture, insert } from "../gestures";
import { ancestors, gapOf, gaps, guides, paddingOf, pick, proportional, rateOf, sameLine, scaled, sizeFor, sizing, snap, writtenUnder } from "../hit";
import { editor } from "../store";
import type { Fitted, Rect } from "../types";
import { openMenu, type MenuEntry } from "./Menu";
import { pickedText, startWriting, Writer, writing } from "./Writer";

type Handle = "e" | "s" | "se";
/** The space a drag widens: between the children of a container, or one side of its padding. */
type Side = "gap" | "top" | "right" | "bottom" | "left";
/**
 * A drag under way. Sizing, widening a space, or moving what is placed with `at`, it is shown on the slide as the
 * source it would write, compiled, and written only when it ends. Moving in the flow, it is shown as the rule found
 * for where it is, and that rule is written when it is let go.
 */
interface Drag {
  kind: "move" | "flow" | "space" | Handle;
  from: [number, number];
  box: Rect;
  at: [number, number] | null;
  line: number;
  base: string;
  /** How far the right and the bottom edge go for each pixel of `w` and `h`, learnt from what is shown. */
  rate: [number, number];
  /** What the handles write, the scale written now, and the property that grows along the parent, to take off. */
  sizing: ReturnType<typeof sizing>;
  scale: number;
  grows: string | null;
  /** The space widened, and the numbers written for it now: the gap, or the four sides of the padding. */
  side: Side | null;
  values: number[];
  /** The properties the pointer asks for (`null` takes one off), and the source last shown. */
  wanted: [string, string | null][] | null;
  shown: string | null;
  /** The edges and middles it can meet; in the flow, the rules found for where it is and the one chosen. */
  lines: { xs: number[]; ys: number[] };
  ways: Fitted[];
  chosen: number;
  /** Where it is asked to go, while the rules for it are being found. */
  aim: [number, number] | null;
}

/** A press on the element picked, not yet a drag: it becomes one once the pointer has moved a little. */
interface Press {
  from: [number, number];
  box: Rect;
  id: number;
}

const CONTAINERS = new Set(["slide", "column", "row", "stack", "grid", "list"]);

/** The value of a property written on the line picked, as the server read it. */
function written(name: string): string | null {
  const i = editor.inspected();
  if (!i?.said || i.line !== editor.line()) return null;
  return i.said.props.find(([n]) => n === name)?.[1].trim() ?? null;
}

/** How the handles of the element picked size it. */
export function sizingOf(): ReturnType<typeof sizing> | null {
  const sel = editor.selected();
  const page = editor.page();
  const box = sel === null ? null : page?.boxes[sel];
  if (!page || !box || sel === null) return null;
  return sizing(page.boxes, sel, editor.defOf(box.line) !== undefined);
}

/** `at x y` written as two plain numbers on the line picked, outside a plot: what a drag moves freely. Read from the
 * source itself, so a drag that starts with the click that picks knows it at once. */
export function placedAt(): [number, number] | null {
  const sel = editor.selected();
  const page = editor.page();
  const l = editor.line();
  if (sel === null || !page || l === null) return null;
  if (page.boxes[page.boxes[sel]?.parent ?? -1]?.kind === "plot") return null;
  const code = editor.lineText(l).replace(/"(?:[^"\\]|\\.)*"/g, '""').replace(/\/\/.*$/, "");
  const m = /(?:^|\s)at\s+(-?\d+(?:\.\d+)?)\s+(-?\d+(?:\.\d+)?)(?=\s|$)/.exec(code);
  return m ? [Number(m[1]), Number(m[2])] : null;
}

/** Moves what is placed with `at` by a few pixels, from the keyboard. */
export function nudge(dx: number, dy: number): boolean {
  const at = placedAt();
  const l = editor.line();
  if (!at || l === null) return false;
  void editor.apply({ op: "set_prop", line: l, name: "at", value: `${Math.round(at[0] + dx)} ${Math.round(at[1] + dy)}` });
  return true;
}

function elementMenu(i: number, at: { x: number; y: number }) {
  const page = editor.page();
  const box = page?.boxes[i];
  if (!page || !box) return;
  const text = pickedText();
  const entries: MenuEntry[] = [];
  if (text) entries.push({ label: "Edit the text", hint: "Enter", run: () => void startWriting(text) });
  if (box.parent !== null) {
    entries.push(
      { label: "Duplicate", icon: "copy", hint: "Ctrl+D", run: () => void elementGesture("duplicate") },
      { label: "Move up", icon: "up", hint: "Alt+↑", run: () => void elementGesture("up") },
      { label: "Move down", icon: "down", hint: "Alt+↓", run: () => void elementGesture("down") },
      { label: "Pick what holds it", hint: "Esc", run: () => editor.pickBox(box.parent) },
    );
  }
  entries.push({ label: "Show in the code", icon: "code", run: () => editor.setTab("code") });
  if (box.parent !== null) entries.push("rule", { label: "Delete", icon: "trash", danger: true, hint: "Delete", run: () => void elementGesture("delete") });
  openMenu(at, entries);
}

/** Over a slide left out for an error: what is shown, and the way to the line. */
function Stale(props: { drawn: boolean }) {
  const error = () => editor.problems()[editor.slide()]?.find((d) => !d.warning) ?? null;
  return (
    <div class="stale-note" role="status">
      <i class="dot error" />
      <span>
        {props.drawn ? "As it was before the error" : "Not drawn yet: it has an error"}
        <Show when={error()}>{(d) => <span class="faint"> · line {d().line}: {d().message}</span>}</Show>
      </span>
      <Show when={error()}>
        {(d) => (
          <button
            class="btn small minor"
            onClick={() => {
              editor.setTab("code");
              editor.pickLine(d().line);
            }}
          >
            Show the line
          </button>
        )}
      </Show>
    </div>
  );
}

export function Canvas() {
  let stage: HTMLDivElement | undefined;
  let sheet: HTMLDivElement | undefined;
  const [room, setRoom] = createSignal({ w: 0, h: 0 });
  const [drag, setDrag] = createSignal<Drag | null>(null);
  const [label, setLabel] = createSignal("");
  const [met, setMet] = createSignal<{ xs: number[]; ys: number[] }>({ xs: [], ys: [] });
  const [ghost, setGhost] = createSignal<Rect | null>(null);
  const [warn, setWarn] = createSignal(false);
  let press: Press | null = null;
  let showing: Promise<void> = Promise.resolve();
  const [dropping, setDropping] = createSignal(false);
  const W = () => editor.compiled()?.width ?? 1920;
  const H = () => editor.compiled()?.height ?? 1080;
  const scale = createMemo(() => Math.max(0.05, Math.min(room().w / W(), room().h / H())));
  onMount(() => {
    if (!stage) return;
    const s = stage;
    const ro = new ResizeObserver(() => {
      const cs = getComputedStyle(s);
      setRoom({ w: s.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight), h: s.clientHeight - parseFloat(cs.paddingTop) - parseFloat(cs.paddingBottom) });
    });
    ro.observe(s);
    onCleanup(() => ro.disconnect());
  });

  const point = (e: PointerEvent | MouseEvent): [number, number] => {
    const r = sheet?.getBoundingClientRect();
    if (!r) return [0, 0];
    return [(e.clientX - r.left) / scale(), (e.clientY - r.top) / scale()];
  };
  const boxes = () => editor.page()?.boxes ?? [];
  const sel = () => editor.selected();
  const selBox = () => {
    const s = sel();
    return s === null ? null : (boxes()[s] ?? null);
  };
  const twins = createMemo(() => {
    const s = selBox();
    return s ? sameLine(boxes(), s.line).filter((i) => i !== sel()) : [];
  });
  const problems = createMemo(() => {
    const d = editor.compiled()?.diagnostics ?? [];
    const out: { box: Rect; error: boolean }[] = [];
    for (const x of d) {
      const b = boxes().find((b) => b.line === x.line && b.parent !== null);
      if (b) out.push({ box: b.box, error: !x.warning });
    }
    return out;
  });

  const endDrag = () => {
    setDrag(null);
    setGhost(null);
    setMet({ xs: [], ys: [] });
  };
  /** Shows what the drag asks for, one compile at a time, always the latest wish. */
  const show = (d: Drag) => {
    showing = showing.then(async () => {
      while (d.wanted) {
        const wanted = d.wanted;
        d.wanted = null;
        let text = d.base;
        try {
          for (const [name, value] of wanted) text = (await change(text, { op: "set_prop", line: d.line, name, value })).source;
        } catch (e) {
          editor.say((e as Error).message);
          continue;
        }
        await editor.preview(text);
        d.shown = text;
        const b = selBox()?.box;
        if (!b || d.kind === "space" || d.kind === "move") continue;
        for (const [name, value] of wanted) {
          const v = Number(value);
          if (name === "w") d.rate[0] = rateOf(v - d.box[2], b[0] + b[2] - (d.box[0] + d.box[2]), d.rate[0]);
          if (name === "h") d.rate[1] = rateOf(v - d.box[3], b[1] + b[3] - (d.box[1] + d.box[3]), d.rate[1]);
          if (name === "scale") d.rate[0] = rateOf((d.box[2] * v) / d.scale - d.box[2], b[0] + b[2] - (d.box[0] + d.box[2]), d.rate[0]);
        }
      }
    });
  };
  const startDrag = (e: PointerEvent, d: Pick<Drag, "kind" | "from" | "box" | "at" | "line"> & Partial<Drag>) => {
    (e.currentTarget as Element).closest("svg")?.setPointerCapture(e.pointerId);
    setDrag({ base: editor.source(), rate: [1, 1], sizing: "size", scale: 1, grows: null, side: null, values: [], wanted: null, shown: null, lines: { xs: [], ys: [] }, ways: [], chosen: 0, aim: null, ...d });
  };
  const begin = (kind: Drag["kind"], e: PointerEvent, box: Rect, at: [number, number] | null, from = point(e)) => {
    const line = editor.line();
    if (line === null) return;
    const page = editor.page();
    const parent = page?.boxes[page.boxes[editor.selected() ?? -1]?.parent ?? -1];
    const main = parent?.kind === "row" ? "w" : parent?.kind === "column" || parent?.kind === "slide" ? "h" : null;
    const grows = written("grow") !== null && main !== null ? main : null;
    startDrag(e, { kind, from, box, at, line, sizing: sizingOf() ?? "size", scale: Number(written("scale") ?? 1) || 1, grows, lines: guides(page?.boxes ?? [], editor.selected() ?? -1) });
    setLabel(kind === "move" && at ? `${at[0]}, ${at[1]}` : `${Math.round(box[2])} × ${Math.round(box[3])}`);
  };
  /** The children that stand on their own lines, under the line of what holds them: one can go next to them. */
  const movable = (i: number) => {
    const b = boxes()[i];
    const parent = boxes()[b?.parent ?? -1];
    return !!b && !!parent && sameLine(boxes(), b.line).length === 1 && writtenUnder(editor.source(), b.line) === parent.line;
  };
  /** What can take an element in: a container written on its own line, or a call that places what is under it. */
  const holds = (i: number) => {
    const b = boxes()[i];
    if (!b) return false;
    const call = editor.defOf(b.line);
    return call ? call.content : CONTAINERS.has(b.kind) && editor.headOf(b.line) === b.kind;
  };
  /** The container whose spaces can be widened: the one picked, or the one that holds what is picked. */
  const spaced = createMemo<number | null>(() => {
    const s = sel();
    if (s === null) return null;
    const own = boxes().some((b) => b.parent === s);
    const c = own && holds(s) ? s : (boxes()[s]?.parent ?? null);
    return c !== null && holds(c) ? c : null;
  });
  /** The bands inside the edges of the container picked, as wide as its padding, to drag. */
  const pads = createMemo<{ side: Side; r: Rect }[]>(() => {
    const c = spaced();
    if (c === null || c !== sel()) return [];
    const box = boxes()[c];
    const p = box ? paddingOf(editor.lineText(box.line)) : null;
    if (!box || !p) return [];
    const [x, y, w, h] = box.box;
    const [t = 0, r = 0, b = 0, l = 0] = p;
    const out: { side: Side; r: Rect }[] = [];
    if (t >= 1) out.push({ side: "top", r: [x, y, w, t] });
    if (b >= 1) out.push({ side: "bottom", r: [x, y + h - b, w, b] });
    if (l >= 1) out.push({ side: "left", r: [x, y + t, l, h - t - b] });
    if (r >= 1) out.push({ side: "right", r: [x + w - r, y + t, r, h - t - b] });
    return out;
  });
  const spaces = createMemo(() => {
    const c = spaced();
    const box = c === null ? null : boxes()[c];
    return c === null || !box || gapOf(editor.lineText(box.line)) === null ? [] : gaps(boxes(), c);
  });
  /** Starts widening a space of the container: its gap, or one side of its padding. */
  const widen = (side: Side, e: PointerEvent) => {
    e.stopPropagation();
    const c = spaced();
    const box = c === null ? null : boxes()[c];
    if (!box) return;
    const code = editor.lineText(box.line);
    const values = side === "gap" ? [gapOf(code) ?? 0] : (paddingOf(code) ?? [0, 0, 0, 0]);
    startDrag(e, { kind: "space", from: point(e), box: box.box, at: null, line: box.line, side, values });
  };
  const down = (e: PointerEvent) => {
    if (e.button !== 0 || writing()) return;
    const [x, y] = point(e);
    const hit = pick(boxes(), x, y);
    // One gesture picks and drags: a press on any element picks it, and moving on drags it.
    if (hit !== sel()) editor.pickBox(hit);
    if (hit === null || boxes()[hit]?.parent === null) return;
    const box = boxes()[hit]?.box ?? [0, 0, 0, 0];
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    press = { from: [x, y], box, id: e.pointerId };
  };
  /** A press that has moved far enough: what is placed with `at` moves freely, anything else moves in the flow. */
  const lift = (p: Press, e: PointerEvent) => {
    press = null;
    let s = sel();
    // What a loop makes moves with the loop: the drag takes the nearest element around it that has a line of its own.
    if (s !== null && !movable(s) && (placedAt() === null || !editor.free())) {
      const whole = ancestors(boxes(), s)
        .reverse()
        .find((i) => i !== s && movable(i));
      if (whole === undefined) {
        editor.say("This element is made by a definition: move it in the code.");
        return;
      }
      editor.pickBox(whole);
      s = whole;
    }
    const box = boxes()[s ?? -1]?.box ?? p.box;
    // Without the free position, what is placed with `at` goes back into the flow too.
    const at = editor.free() ? placedAt() : null;
    begin(at ? "move" : "flow", e, box, at, p.from);
  };
  const startResize = (kind: Handle, e: PointerEvent) => {
    e.stopPropagation();
    const b = selBox();
    if (b) begin(kind, e, b.box, null);
  };
  /** What the pointer asks for: `at` moved by it, a wider space, or `w`, `h` or `scale` that bring the edge to it. */
  const wish = (d: Drag, e: PointerEvent): [string, string | null][] => {
    const [x, y] = point(e);
    const dx = x - d.from[0];
    const dy = y - d.from[1];
    const [bx, by, bw, bh] = d.box;
    if (d.kind === "space") {
      const across = boxes()[spaced() ?? -1]?.kind === "row";
      const grow = { gap: across ? dx : dy, top: dy, bottom: -dy, left: dx, right: -dx }[d.side ?? "gap"];
      if (d.side === "gap") {
        const g = Math.max(0, Math.round((d.values[0] ?? 0) + grow));
        setLabel(`gap ${g}`);
        return [["gap", String(g)]];
      }
      const k = ["top", "right", "bottom", "left"].indexOf(d.side ?? "top");
      const v = d.values.map((n, i) => (i === k ? Math.max(0, Math.round(n + grow)) : n));
      setLabel(`padding ${v.join(" ")}`);
      return [["padding", v.join(" ")]];
    }
    // The edges it meets pull it onto them, a few pixels of the screen away; Ctrl lets it go anywhere.
    const reach = e.ctrlKey ? 0 : 6 / scale();
    if (d.kind === "move" && d.at) {
      const sx = snap([bx + dx, bx + dx + bw / 2, bx + dx + bw], d.lines.xs, reach);
      const sy = snap([by + dy, by + dy + bh / 2, by + dy + bh], d.lines.ys, reach);
      setMet({ xs: sx.at, ys: sy.at });
      const at = [Math.round(d.at[0] + dx + sx.delta), Math.round(d.at[1] + dy + sy.delta)];
      setLabel(`${at[0]}, ${at[1]}`);
      return [["at", `${at[0]} ${at[1]}`]];
    }
    const sx = d.kind === "s" ? { delta: 0, at: [] } : snap([bx + bw + dx], d.lines.xs, reach);
    const sy = d.kind === "e" || d.sizing === "scale" ? { delta: 0, at: [] } : snap([by + bh + dy], d.lines.ys, reach);
    setMet({ xs: sx.at, ys: sy.at });
    if (d.sizing === "scale") {
      const k = scaled(d.scale, bw, sizeFor(bw, dx + sx.delta, d.rate[0]));
      setLabel(`${Math.round(k * 100)} %`);
      return [["scale", String(k)]];
    }
    let w = d.kind === "s" ? Math.round(bw) : sizeFor(bw, dx + sx.delta, d.rate[0]);
    let h = d.kind === "e" ? Math.round(bh) : sizeFor(bh, dy + sy.delta, d.rate[1]);
    if (d.kind === "se" && (e.shiftKey || d.sizing === "picture")) [w, h] = proportional([bw, bh], [w, h]);
    setLabel(d.kind === "e" ? `${w}` : d.kind === "s" ? `${h}` : `${w} × ${h}`);
    const out: [string, string | null][] = [];
    if (d.kind !== "s") out.push(["w", String(w)]);
    if (d.kind !== "e") out.push(["h", String(h)]);
    if (d.grows && out.some(([n]) => n === d.grows)) out.push(["grow", null]);
    return out;
  };
  /** Shows a rule found for an element dragged in the flow: the slide as it writes it, and the change in words. */
  const choose = (d: Drag, k: number) => {
    const way = d.ways[k];
    if (!way) return;
    d.chosen = k;
    setWarn(!way.landed);
    setLabel(`${way.says}${d.ways.length > 1 ? "   Tab: another way" : ""}`);
    void editor.preview(way.source);
  };
  /** Finds the rules for where the element is, one search at a time, always for the latest point. */
  const seek = (d: Drag) => {
    showing = showing.then(async () => {
      while (d.aim) {
        const aim = d.aim;
        d.aim = null;
        const p = editor.path();
        if (p === null) return;
        try {
          const twins = sameLine(boxes(), d.line);
          d.ways = await fit(p, d.base, d.line, Math.max(0, twins.indexOf(sel() ?? -1)), aim, 6 / scale(), editor.free(), editor.symmetric());
          if (drag() === d) choose(d, 0);
        } catch (e) {
          editor.say((e as Error).message);
        }
      }
    });
  };
  const move = (e: PointerEvent) => {
    const [x, y] = point(e);
    if (press && Math.hypot(x - press.from[0], y - press.from[1]) * scale() > 4) lift(press, e);
    const d = drag();
    if (d?.kind === "flow") {
      // Its edges and middle are pulled onto those of the other elements, with a line; Ctrl lets it go anywhere.
      const [bx, by, bw, bh] = d.box;
      const reach = e.ctrlKey ? 0 : 6 / scale();
      const [gx, gy] = [bx + x - d.from[0], by + y - d.from[1]];
      const sx = snap([gx, gx + bw / 2, gx + bw], d.lines.xs, reach);
      const sy = snap([gy, gy + bh / 2, gy + bh], d.lines.ys, reach);
      setMet({ xs: sx.at, ys: sy.at });
      setGhost([gx + sx.delta, gy + sy.delta, bw, bh]);
      d.aim = [Math.round(gx + sx.delta), Math.round(gy + sy.delta)];
      seek(d);
      return;
    }
    if (d) {
      d.wanted = wish(d, e);
      show(d);
      return;
    }
    if (!press) editor.setHovered(pick(boxes(), x, y));
  };
  /** Drops a press or a drag under way and shows the slide as the source has it: Esc, or a pointer that was taken away. */
  const cancel = () => {
    press = null;
    const d = drag();
    if (!d) return;
    d.ways = [];
    d.aim = null;
    d.wanted = null;
    endDrag();
    setLabel("");
    void showing.then(() => editor.preview(editor.source()));
  };
  // While an element is dragged in the flow, Tab shows the next rule found; Esc puts everything back, in any drag.
  onMount(() => {
    const keys = (e: KeyboardEvent) => {
      const d = drag();
      if (!d && !press) return;
      if (e.key === "Tab" && d?.kind === "flow" && d.ways.length > 1) {
        e.preventDefault();
        e.stopPropagation();
        choose(d, (d.chosen + (e.shiftKey ? d.ways.length - 1 : 1)) % d.ways.length);
      }
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        cancel();
      }
    };
    addEventListener("keydown", keys, true);
    onCleanup(() => removeEventListener("keydown", keys, true));
  });
  const up = (e: PointerEvent) => {
    press = null;
    const d = drag();
    if (!d) return;
    if (d.kind === "flow") {
      endDrag();
      // The rule shown when it is let go is the one written: one change, one step to undo.
      void showing.then(async () => {
        const way = d.ways[d.chosen];
        if (way && way.source !== d.base) await editor.write(way.source, way.line, false);
        else await editor.preview(editor.source());
      });
      return;
    }
    const [x, y] = point(e);
    if (x !== d.from[0] || y !== d.from[1]) {
      d.wanted = wish(d, e);
      show(d);
    }
    endDrag();
    void showing.then(async () => {
      if (d.shown !== null && d.shown !== d.base) await editor.write(d.shown, d.kind === "space" ? (editor.line() ?? d.line) : d.line, false);
      else if (d.shown !== null) await editor.preview(editor.source());
    });
  };
  const dbl = (e: MouseEvent) => {
    const [x, y] = point(e);
    const texts = editor.page()?.texts ?? [];
    const hit = [...texts].reverse().find((t) => x >= t.box[0] && x <= t.box[0] + t.box[2] && y >= t.box[1] && y <= t.box[1] + t.box[3]);
    if (hit) void startWriting(hit);
  };
  const context = (e: MouseEvent) => {
    e.preventDefault();
    const [x, y] = point(e);
    const hit = pick(boxes(), x, y);
    if (hit === null) return;
    editor.pickBox(hit);
    queueMicrotask(() => elementMenu(hit, { x: e.clientX, y: e.clientY }));
  };
  /** Where the label of a drag sits: under what is dragged, the space widened, or what is sized. */
  const labelAt = (): Rect | null => {
    const d = drag();
    if (!d || !label()) return null;
    return d.kind === "flow" ? ghost() : d.kind === "space" ? d.box : (selBox()?.box ?? null);
  };
  const hs = () => 9 / scale();
  const R = (props: { r: Rect; class: string }) => <rect class={props.class} x={props.r[0]} y={props.r[1]} width={Math.max(props.r[2], 0.5)} height={Math.max(props.r[3], 0.5)} />;

  return (
    <div
      class="stage"
      classList={{ dropping: dropping() }}
      ref={stage}
      onDragOver={(e) => {
        if (!e.dataTransfer?.types.includes("Files")) return;
        e.preventDefault();
        setDropping(true);
      }}
      onDragLeave={() => setDropping(false)}
      onDrop={(e) => {
        if (!e.dataTransfer?.files.length) return;
        e.preventDefault();
        setDropping(false);
        const [x, y] = point(e);
        void addImages([...e.dataTransfer.files], [Math.max(0, x - 320), Math.max(0, y - 180)]);
      }}
    >
      <Show
        when={editor.page()}
        fallback={
          <div class="empty">
            <Show when={editor.path()} fallback={<h2>Open a deck</h2>}>
              <Show when={editor.compiled()} fallback={<p>{editor.unread() ? "The deck could not be read." : "Opening the deck…"}</p>}>
                <h2>No slides yet</h2>
                <p>Add one with New slide on the left, or write it in the code.</p>
                <button class="btn" onClick={() => void insert('text "Title"')}>
                  Write the first slide
                </button>
              </Show>
            </Show>
          </div>
        }
      >
        {(page) => (
          <div class="sheet" classList={{ stale: page().broken }} ref={sheet} style={{ width: `${W() * scale()}px`, height: `${H() * scale()}px` }}>
            <div class="svg" innerHTML={page().svg} />
            <Show when={page().broken}>
              <Stale drawn={page().svg !== ""} />
            </Show>
            <svg
              class="overlay"
              viewBox={`0 0 ${W()} ${H()}`}
              preserveAspectRatio="none"
              onPointerDown={down}
              onPointerMove={move}
              onPointerUp={up}
              onPointerCancel={cancel}
              onLostPointerCapture={cancel}
              onPointerLeave={() => editor.setHovered(null)}
              onDblClick={dbl}
              onContextMenu={context}
              style={{ cursor: drag()?.kind === "move" || (placedAt() && editor.hovered() === sel()) ? "move" : "default" }}
            >
              <For each={problems()}>{(p) => <R r={p.box} class={p.error ? "problem error" : "problem"} />}</For>
              <Show when={editor.hovered() !== null && editor.hovered() !== sel() && !drag()}>
                <R r={boxes()[editor.hovered() ?? 0]?.box ?? [0, 0, 0, 0]} class="hover" />
              </Show>
              <For each={twins()}>{(i) => <R r={boxes()[i]?.box ?? [0, 0, 0, 0]} class="twin" />}</For>
              <Show when={selBox()}>
                {(b) => (
                  <>
                    <R r={b().box} class="picked" />
                    <Show when={b().parent !== null && !writing()}>
                      <Show when={sizingOf() !== "scale"}>
                        <rect class="handle e" x={b().box[0] + b().box[2] - hs() / 2} y={b().box[1] + b().box[3] / 2 - hs() / 2} width={hs()} height={hs()} onPointerDown={(e) => startResize("e", e)} />
                      </Show>
                      <Show when={sizingOf() === "size" || sizingOf() === "picture"}>
                        <rect class="handle s" x={b().box[0] + b().box[2] / 2 - hs() / 2} y={b().box[1] + b().box[3] - hs() / 2} width={hs()} height={hs()} onPointerDown={(e) => startResize("s", e)} />
                      </Show>
                      <Show when={sizingOf() !== "width"}>
                        <rect class="handle se" x={b().box[0] + b().box[2] - hs() / 2} y={b().box[1] + b().box[3] - hs() / 2} width={hs()} height={hs()} onPointerDown={(e) => startResize("se", e)} />
                      </Show>
                    </Show>
                  </>
                )}
              </Show>
              <Show when={!drag() || drag()?.kind === "space"}>
                <For each={spaces()}>{(r) => <rect class="space gap" classList={{ across: boxes()[spaced() ?? -1]?.kind === "row" }} x={r[0]} y={r[1]} width={r[2]} height={r[3]} onPointerDown={(e) => widen("gap", e)} />}</For>
                <For each={pads()}>{(p) => <rect class={`space pad ${p.side}`} x={p.r[0]} y={p.r[1]} width={p.r[2]} height={p.r[3]} onPointerDown={(e) => widen(p.side, e)} />}</For>
              </Show>
              <For each={met().xs}>{(x) => <line class="guide" x1={x} y1={0} x2={x} y2={H()} />}</For>
              <For each={met().ys}>{(y) => <line class="guide" x1={0} y1={y} x2={W()} y2={y} />}</For>
              <Show when={drag()?.kind === "flow" && ghost()}>{(g) => <R r={g()} class="ghost" />}</Show>
              <Show when={labelAt()}>
                {(r) => (
                  <>
                    <rect class="size-bg" classList={{ warn: warn() }} x={r()[0]} y={r()[1] + r()[3] + 6 / scale()} width={(label().length * 7 + 14) / scale()} height={20 / scale()} rx={4 / scale()} />
                    <text class="size" x={r()[0] + 6 / scale()} y={r()[1] + r()[3] + 20 / scale()} style={{ "font-size": `${11 / scale()}px` }}>
                      {label()}
                    </text>
                  </>
                )}
              </Show>
            </svg>
            <Show when={writing()}>
              <Writer scale={scale()} height={H() * scale()} />
            </Show>
          </div>
        )}
      </Show>
    </div>
  );
}
