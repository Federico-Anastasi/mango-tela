// Writing a text of the slide in place: a field over the text, kept to the source as it is typed.

import { createSignal, onMount } from "solid-js";
import { change, textOf } from "../api";
import { editor } from "../store";
import type { Rect, TextBox } from "../types";

const [writing, setWriting] = createSignal<{ line: number; shown: string; base: string; box: Rect; value: string } | null>(null);

export { writing };

/** Writes a text of the slide in place, when its words are written in quotes on its line. */
export async function startWriting(t: TextBox) {
  const words = await textOf(editor.source(), t.line, t.text).catch(() => null);
  if (words === null) {
    editor.say(`This text is made from values: change it in the code, on line ${t.line}.`);
    return;
  }
  editor.pickLine(t.line);
  setWriting({ line: t.line, shown: t.text, base: editor.source(), box: t.box, value: words });
}

/** The text of the element picked, if it has one written in quotes. */
export function pickedText(): TextBox | null {
  const page = editor.page();
  const sel = editor.selected();
  const box = sel === null ? null : page?.boxes[sel];
  if (!page || !box) return null;
  const [x, y, w, h] = box.box;
  return page.texts.find((t) => t.line === box.line && t.box[0] >= x - 1 && t.box[1] >= y - 1 && t.box[0] + t.box[2] <= x + w + 1 && t.box[1] + t.box[3] <= y + h + 1) ?? null;
}

export function Writer(props: { scale: number; height: number }) {
  let field: HTMLTextAreaElement | undefined;
  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const w = () => writing();
  const push = (value: string) => {
    const s = w();
    if (!s) return;
    const mine = ++seq;
    clearTimeout(timer);
    timer = setTimeout(async () => {
      try {
        const out = await change(s.base, { op: "set_text", line: s.line, shown: s.shown, text: value });
        if (mine === seq) await editor.write(out.source, s.line, true);
      } catch (e) {
        editor.say((e as Error).message);
      }
    }, 120);
  };
  const close = (keep: boolean) => {
    const s = w();
    clearTimeout(timer);
    seq++;
    setWriting(null);
    if (!s) return;
    if (!keep) void editor.write(s.base, s.line, false);
    else
      void change(s.base, { op: "set_text", line: s.line, shown: s.shown, text: s.value })
        .then((out) => editor.write(out.source, s.line, true))
        .catch((e: Error) => editor.say(e.message));
  };
  onMount(() => {
    field?.focus();
    field?.select();
  });
  const place = () => {
    const s = w();
    if (!s) return {};
    const [x, y, , h] = s.box;
    const below = (y + h) * props.scale + 10;
    const top = below + 150 > props.height ? Math.max(0, y * props.scale - 150) : below;
    return { left: `${Math.max(0, x * props.scale)}px`, top: `${top}px` };
  };
  return (
    <div class="writer" style={place()} onPointerDown={(e) => e.stopPropagation()}>
      <textarea
        ref={field}
        value={w()?.value ?? ""}
        aria-label="The words of the text"
        onInput={(e) => {
          const value = e.currentTarget.value;
          const s = w();
          if (s) setWriting({ ...s, value });
          push(value);
        }}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") close(false);
          if (e.key === "Enter" && !e.shiftKey) {
            e.preventDefault();
            close(true);
          }
        }}
        onBlur={() => close(true)}
      />
      <div class="hint">
        <span>
          <span class="kbd">*word*</span> takes the accent colour
        </span>
        <span>
          <span class="kbd">Enter</span> done · <span class="kbd">Shift+Enter</span> new line · <span class="kbd">Esc</span> undo
        </span>
      </div>
    </div>
  );
}
