// What the speaker says over the slide shown: its own `notes` lines, written here as paragraphs.

import { createEffect, createResource, createSignal, Show } from "solid-js";
import { change, notesOf } from "../api";
import { editor } from "../store";

export function Notes() {
  const slideLine = () => editor.page()?.line ?? null;
  const [own] = createResource(
    () => {
      const l = slideLine();
      return l === null ? null : { text: editor.source(), l };
    },
    (k) => notesOf(k.text, k.l).catch(() => ({ text: "", fixed: [] as number[] })),
  );
  const [value, setValue] = createSignal("");
  const [focused, setFocused] = createSignal(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  createEffect(() => {
    const o = own();
    if (o && !focused()) setValue(o.text);
  });
  /** Notes go under a `slide` line, or under the call of a definition that places what is written under it. */
  const blocked = () => {
    const l = slideLine();
    if (l === null) return null;
    if (editor.headOf(l) === "slide") return null;
    const d = editor.defOf(l);
    return d && !d.content ? d.name : null;
  };
  const flush = async (text: string) => {
    clearTimeout(timer);
    const l = slideLine();
    if (l === null || text === own()?.text) return;
    try {
      const out = await change(editor.source(), { op: "set_notes", line: l, text });
      await editor.write(out.source, null, true);
    } catch (e) {
      editor.say((e as Error).message);
    }
  };
  return (
    <Show when={editor.page()}>
      <div class="card notes">
        <div class="notes-top">
          <label class="label" for="notes">
            Notes
          </label>
          <span class="faint">Only the speaker sees them</span>
        </div>
        <Show
          when={!blocked()}
          fallback={<div class="why">This slide is made by `{blocked()}`, which takes nothing under its call: its notes are written in the definition.</div>}
        >
          <textarea
            id="notes"
            value={value()}
            placeholder="What you say over this slide. An empty line starts a new paragraph."
            onFocus={() => setFocused(true)}
            onBlur={(e) => {
              setFocused(false);
              void flush(e.currentTarget.value);
            }}
            onInput={(e) => {
              const text = e.currentTarget.value;
              setValue(text);
              clearTimeout(timer);
              timer = setTimeout(() => void flush(text), 450);
            }}
            onKeyDown={(e) => e.stopPropagation()}
          />
        </Show>
        <Show when={(own()?.fixed.length ?? 0) > 0}>
          <div class="why">
            More notes are made from values in the code, on line {own()?.fixed.join(", ")}: they are changed there.
          </div>
        </Show>
      </div>
    </Show>
  );
}
