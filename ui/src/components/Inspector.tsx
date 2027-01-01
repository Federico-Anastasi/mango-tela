// Design: what the element picked is, where it is written, its values and its properties, each with the control its
// values ask for. Every change rewrites the element's line.

import { createEffect, createMemo, createSignal, For, type JSX, on, Show } from "solid-js";
import { applies, COMMON, control, GROUPS } from "../controls";
import { quoted, slideGesture, elementGesture, unquoted } from "../gestures";
import { ancestors, sameLine } from "../hit";
import { editor } from "../store";
import type { PropDef } from "../types";
import { Icon } from "./Icon";
import { openMenu, type MenuEntry } from "./Menu";

/** A field that writes its value when Enter is pressed or it is left, if it changed. */
function Field(props: { value: string; mono?: boolean; long?: boolean; placeholder?: string; label: string; onCommit: (v: string) => void }) {
  const [draft, setDraft] = createSignal<string | null>(null);
  const shown = () => draft() ?? props.value;
  const commit = () => {
    const d = draft();
    setDraft(null);
    if (d !== null && d !== props.value) props.onCommit(d);
  };
  const keys = (e: KeyboardEvent & { currentTarget: HTMLInputElement | HTMLTextAreaElement }) => {
    e.stopPropagation();
    if (e.key === "Enter" && !(props.long && e.shiftKey)) {
      e.preventDefault();
      commit();
    }
    if (e.key === "Escape") {
      setDraft(null);
      e.currentTarget.blur();
    }
  };
  return props.long ? (
    <textarea class="field" classList={{ mono: props.mono }} rows={Math.min(5, shown().split("\n").length + 1)} aria-label={props.label} value={shown()} placeholder={props.placeholder} onInput={(e) => setDraft(e.currentTarget.value)} onBlur={commit} onKeyDown={keys} />
  ) : (
    <input class="field" classList={{ mono: props.mono }} aria-label={props.label} value={shown()} placeholder={props.placeholder} onInput={(e) => setDraft(e.currentTarget.value)} onBlur={commit} onKeyDown={keys} />
  );
}

/** A value of a call: its words when it is plain words in quotes, the code otherwise. */
function ValueField(props: { value: string; label: string; placeholder?: string; onCommit: (v: string) => void }) {
  const words = () => unquoted(props.value);
  return (
    <Show when={words() !== null} fallback={<Field mono label={props.label} value={props.value} placeholder={props.placeholder} onCommit={props.onCommit} />}>
      <Field long label={props.label} value={words() ?? ""} onCommit={(v) => props.onCommit(quoted(v))} />
    </Show>
  );
}

const plainNumber = (v: string) => /^-?\d+(\.\d+)?$/.test(v.trim());

function Stepper(props: { value: string; step: number; label: string; empty: string; onSet: (v: string) => void }) {
  const bump = (d: number) => {
    const n = plainNumber(props.value) ? Number(props.value) : 0;
    const digits = props.step < 1 ? 2 : 0;
    props.onSet(String(Number((n + d * props.step).toFixed(digits))));
  };
  return (
    <div class="stepper">
      <button class="btn icon small minor" onClick={() => bump(-1)} aria-label={`Less ${props.label}`} disabled={props.value !== "" && !plainNumber(props.value)}>
        −
      </button>
      <Field mono label={props.label} value={props.value} placeholder={props.empty} onCommit={props.onSet} />
      <button class="btn icon small minor" onClick={() => bump(1)} aria-label={`More ${props.label}`} disabled={props.value !== "" && !plainNumber(props.value)}>
        +
      </button>
    </div>
  );
}

/** The colour a value names: a colour of the deck, or one written as #hex. */
function colourOf(v: string): string | null {
  const first = v.trim().split(/\s+/)[0] ?? "";
  if (/^#[0-9a-fA-F]{3,8}$/.test(first)) return first;
  return editor.compiled()?.palette.find((p) => p.name === first)?.color ?? null;
}

function Paint(props: { def: PropDef; value: string; onSet: (v: string | null) => void }) {
  let picker: HTMLInputElement | undefined;
  /** What follows the colour on the line, such as the width of a stroke, stays. */
  const rest = () => props.value.trim().split(/\s+/).slice(1).join(" ");
  const write = (c: string) => props.onSet(rest() ? `${c} ${rest()}` : c);
  const choose = (at: HTMLElement) => {
    const entries: MenuEntry[] = [{ head: "Colours of this deck" }];
    for (const p of editor.compiled()?.palette ?? []) entries.push({ label: p.name, sub: p.color, swatch: p.color, run: () => write(p.name) });
    if ((editor.compiled()?.palette.length ?? 0) === 0) entries.push({ head: "None named yet: write let name = #hex" });
    entries.push("rule", { label: "accent", sub: "The deck's accent colour", run: () => write("accent") }, { label: "Another colour…", run: () => picker?.click() });
    if (props.def.values.includes("none")) entries.push({ label: "none", sub: "Nothing", run: () => props.onSet("none") });
    openMenu(at, entries);
  };
  return (
    <div class="paint">
      <button class="swatch" onClick={(e) => choose(e.currentTarget)} aria-label={`Choose the ${props.def.name} colour`}>
        <i style={{ background: colourOf(props.value) ?? "transparent" }} />
      </button>
      <input ref={picker} type="color" hidden value={(colourOf(props.value) ?? "#000000").slice(0, 7)} onChange={(e) => write(e.currentTarget.value.toUpperCase())} />
      <Field mono label={props.def.name} value={props.value} placeholder="—" onCommit={(v) => props.onSet(v.trim() === "" ? null : v)} />
    </div>
  );
}

function Control(props: { def: PropDef; value: string | undefined; onSet: (v: string | null) => void }): JSX.Element {
  const c = control(props.def);
  const v = () => props.value ?? "";
  switch (c.kind) {
    case "flag":
      return <button class="switch" classList={{ on: props.value !== undefined }} role="switch" aria-checked={props.value !== undefined} aria-label={props.def.name} onClick={() => props.onSet(props.value === undefined ? "" : null)} />;
    case "number":
      return <Stepper label={props.def.name} value={v()} step={c.step} empty={props.def.values.includes("auto") || props.def.group === "text" ? "auto" : "—"} onSet={(x) => props.onSet(x.trim() === "" ? null : x)} />;
    case "choice":
      return c.options.length <= 3 && c.options.every((o) => o.length <= 7) ? (
        <div class="segments" role="radiogroup" aria-label={props.def.name}>
          <For each={c.options}>
            {(o) => (
              <button classList={{ on: v() === o }} role="radio" aria-checked={v() === o} onClick={() => props.onSet(v() === o ? null : o)}>
                {o}
              </button>
            )}
          </For>
        </div>
      ) : (
        <select class="field" aria-label={props.def.name} value={v()} onChange={(e) => props.onSet(e.currentTarget.value || null)}>
          <option value="">—</option>
          <Show when={v() !== "" && !c.options.includes(v())}>
            <option value={v()}>{v()}</option>
          </Show>
          <For each={c.options}>{(o) => <option value={o}>{o}</option>}</For>
        </select>
      );
    case "font": {
      const fonts = () => editor.language()?.fonts ?? [];
      const name = () => unquoted(v()) ?? v();
      return (
        <select class="field" aria-label="font" value={name()} onChange={(e) => props.onSet(e.currentTarget.value ? quoted(e.currentTarget.value) : null)}>
          <option value="">—</option>
          <Show when={name() !== "" && !fonts().includes(name())}>
            <option value={name()}>{name()}</option>
          </Show>
          <For each={fonts()}>{(f) => <option value={f}>{f}</option>}</For>
        </select>
      );
    }
    case "color":
    case "paint":
      return <Paint def={props.def} value={v()} onSet={props.onSet} />;
    default:
      return <Field mono label={props.def.name} value={v()} placeholder="—" onCommit={(x) => props.onSet(x.trim() === "" ? null : x)} />;
  }
}

/** The definition's own lines, in the file that writes them, in the code. */
async function openDefinition(file: string, line: number) {
  if (file && file !== editor.path()) {
    const dir = editor.path()?.includes("/") ? (editor.path() ?? "").slice(0, (editor.path() ?? "").lastIndexOf("/") + 1) : "";
    await editor.open(`${dir}${file}`);
  }
  editor.setTab("code");
  editor.pickLine(line);
}

const ELEMENT_VALUE: Record<string, string> = { text: "Text", image: "File", grid: "Columns", table: "Columns", poly: "Points", span: "Text", notes: "Notes" };

export function Inspector() {
  const [added, setAdded] = createSignal<string[]>([]);
  const target = createMemo(() => editor.line() ?? editor.page()?.line ?? null);
  createEffect(on(target, () => setAdded([])));
  const said = () => {
    const i = editor.inspected();
    return i && i.line === target() ? i.said : null;
  };
  const box = () => {
    const s = editor.selected();
    return s === null ? null : (editor.page()?.boxes[s] ?? null);
  };
  const isSlide = () => editor.line() === null || box()?.parent === null;
  const call = () => {
    const t = target();
    return t === null ? undefined : editor.defOf(t);
  };
  /** The kind of element it is, or, for a call, the kind of what the definition draws. */
  const kind = () => said()?.head ?? box()?.kind ?? "slide";
  const drawn = () => (call() ? (box()?.kind ?? "column") : kind());
  const twins = () => {
    const b = box();
    return b ? sameLine(editor.page()?.boxes ?? [], b.line).length : 0;
  };
  const problems = () => (editor.compiled()?.diagnostics ?? []).filter((d) => d.line === target());
  const written = () => new Map(said()?.props ?? []);
  const set = (name: string, value: string | null) => {
    const t = target();
    if (t !== null) void editor.apply({ op: "set_prop", line: t, name, value });
  };
  const defs = () => editor.language()?.props ?? [];
  /** The rows of a group: the properties written, the common ones for this kind, and those just added. */
  const rows = (group: PropDef["group"]) => {
    const w = written();
    // On a call, what the definition writes inside wins: only what the call itself writes is shown.
    const common = call() ? [] : (COMMON[drawn()] ?? []);
    const names = new Set([...w.keys(), ...common, ...added()]);
    return defs().filter((p) => p.group === group && names.has(p.name) && applies(p, drawn(), call() !== undefined));
  };
  const addable = () => {
    const shown = new Set([...written().keys(), ...(call() ? [] : (COMMON[drawn()] ?? [])), ...added()]);
    return defs().filter((p) => !shown.has(p.name) && !p.on.every((o) => o === "deck") && applies(p, drawn(), call() !== undefined));
  };
  const addMenu = (at: HTMLElement) => {
    const entries: MenuEntry[] = [];
    for (const g of GROUPS) {
      const ps = addable().filter((p) => p.group === g.group);
      if (!ps.length) continue;
      entries.push({ head: g.title });
      for (const p of ps)
        entries.push({
          label: p.name,
          sub: p.doc,
          run: () => {
            if (p.max === 0) set(p.name, "");
            else setAdded([...added(), p.name]);
          },
        });
    }
    openMenu(at, entries);
  };
  /** The values of the line: a definition's, each by its name; an element's own, such as a text's words. */
  const values = createMemo(() => {
    const s = said();
    if (!s) return [];
    const d = call();
    if (!d) return s.args.map((a, index) => ({ label: index === 0 ? (ELEMENT_VALUE[s.head] ?? "Value") : `Value ${index + 1}`, text: a.text, index, name: null as string | null, has: true }));
    const named = new Map(s.args.filter((a) => a.name !== null).map((a) => [a.name ?? "", a.text]));
    const positional = s.args.filter((a) => a.name === null);
    let next = 0;
    return d.params.map((p) => {
      if (named.has(p.name)) return { label: p.name, text: named.get(p.name) ?? "", index: 0, name: p.name, has: true };
      const at = next++;
      const a = positional[at];
      return a ? { label: p.name, text: a.text, index: at, name: null, has: true } : { label: p.name, text: "", index: at, name: p.name, has: false };
    });
  });
  const setValue = (v: { index: number; name: string | null }, text: string) => {
    const t = target();
    if (t === null || text.trim() === "") return;
    void editor.apply({ op: "set_arg", line: t, index: v.index, name: v.name, value: text, params: call()?.params.map((p) => p.name) ?? [] });
  };
  /** The element picked and those around it, outermost first. */
  const crumbs = () => {
    const s = editor.selected();
    const boxes = editor.page()?.boxes ?? [];
    return (s === null ? [] : ancestors(boxes, s)).map((i) => ({ i, name: editor.headOf(boxes[i]?.line ?? 0) || (boxes[i]?.kind ?? "") }));
  };

  return (
    <div class="inspector">
      <Show when={editor.page()} fallback={<div class="card hint-card">Open a deck to see its slides here.</div>}>
        <div class="who">
          <div>
            <h3>{isSlide() && !call() ? `Slide ${editor.slide() + 1}` : kind()}</h3>
            <span class="where">
              <button onClick={() => editor.setTab("code")} title="Show it in the code">
                line {target()}
              </button>
              <Show when={call()}>
                {(d) => (
                  <>
                    {" · a definition from "}
                    <button onClick={() => void openDefinition(d().file, d().line)} title="Open the definition">
                      {d().file || "this deck"}
                    </button>
                  </>
                )}
              </Show>
            </span>
          </div>
          <div class="acts">
            <button class="btn icon small minor" title="Duplicate (Ctrl+D)" aria-label="Duplicate" onClick={() => (isSlide() ? void slideGesture(editor.slide(), "duplicate") : void elementGesture("duplicate"))}>
              <Icon name="copy" />
            </button>
            <button class="btn icon small danger" title="Delete (Delete)" aria-label="Delete" onClick={() => (isSlide() ? void slideGesture(editor.slide(), "delete") : void elementGesture("delete"))}>
              <Icon name="trash" />
            </button>
          </div>
        </div>
        <Show when={crumbs().length > 1}>
          <nav class="crumbs" aria-label="Where it sits">
            <For each={crumbs()}>
              {(c, k) => (
                <>
                  <Show when={k() > 0}>
                    <span class="sep">›</span>
                  </Show>
                  <button classList={{ on: c.i === editor.selected() }} onClick={() => editor.pickBox(c.i)}>
                    {c.name}
                  </button>
                </>
              )}
            </For>
          </nav>
        </Show>
        <Show when={twins() > 1}>
          <div class="card hint-card">This line draws {twins()} elements, in a loop or a definition: a change here changes all of them.</div>
        </Show>
        <Show when={problems().length > 0}>
          <div class="group">
            <span class="label">Problems</span>
            <div class="card rows">
              <For each={problems()}>
                {(d) => (
                  <div class="prow wide">
                    <span>
                      <i class={`dot ${d.warning ? "ring" : "error"}`} style={{ display: "inline-block", "margin-right": "8px" }} />
                      {d.message}
                    </span>
                  </div>
                )}
              </For>
            </div>
          </div>
        </Show>
        <Show when={values().length > 0}>
          <div class="group">
            <span class="label">{call() ? "Values" : "Content"}</span>
            <div class="card rows">
              <For each={values()}>
                {(v) => (
                  <div class="prow wide" classList={{ set: v.has }}>
                    <span class="name">{v.label}</span>
                    <ValueField label={v.label} value={v.text} placeholder={v.has ? undefined : "its default"} onCommit={(t) => setValue(v, t)} />
                  </div>
                )}
              </For>
            </div>
          </div>
        </Show>
        <For each={GROUPS}>
          {(g) => (
            <Show when={rows(g.group).length > 0}>
              <div class="group">
                <span class="label">{g.title}</span>
                <div class="card rows">
                  <For each={rows(g.group)}>
                    {(p) => (
                      <div class="prow" classList={{ set: written().has(p.name) }} title={p.doc}>
                        <span class="name">{p.name}</span>
                        <Control def={p} value={written().get(p.name)} onSet={(v) => set(p.name, v)} />
                        <Show when={written().has(p.name)} fallback={<span />}>
                          <button class="btn icon small minor x" aria-label={`Take ${p.name} off`} title={`Take ${p.name} off`} onClick={() => set(p.name, null)}>
                            <Icon name="close" size={14} />
                          </button>
                        </Show>
                      </div>
                    )}
                  </For>
                </div>
              </div>
            </Show>
          )}
        </For>
        <Show when={said()}>
          <div class="add">
            <button class="btn minor" onClick={(e) => addMenu(e.currentTarget)}>
              <Icon name="plus" />
              Add a property
            </button>
          </div>
        </Show>
      </Show>
    </div>
  );
}
