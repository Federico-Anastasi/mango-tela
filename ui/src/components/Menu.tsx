// One menu at a time, opened under a button or where the pointer is: arrows move, Enter chooses, Esc closes.

import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { Icon, type IconName } from "./Icon";

export interface MenuItem {
  label: string;
  sub?: string;
  hint?: string;
  icon?: IconName;
  /** A colour shown before the label. */
  swatch?: string;
  danger?: boolean;
  on?: boolean;
  run: () => void;
}
export type MenuEntry = MenuItem | "rule" | { head: string };

interface Open {
  x: number;
  y: number;
  /** The menu opens above the point when it would not fit below it. */
  above: number;
  entries: MenuEntry[];
}

const [open, setOpen] = createSignal<Open | null>(null);

export function openMenu(at: HTMLElement | { x: number; y: number }, entries: MenuEntry[]) {
  if (at instanceof HTMLElement) {
    const r = at.getBoundingClientRect();
    setOpen({ x: r.left, y: r.bottom + 4, above: r.top - 4, entries });
  } else {
    setOpen({ x: at.x, y: at.y, above: at.y, entries });
  }
}

export const closeMenu = () => setOpen(null);

const isItem = (e: MenuEntry): e is MenuItem => typeof e === "object" && "run" in e;

function Panel(props: { open: Open }) {
  let el: HTMLDivElement | undefined;
  const [pos, setPos] = createSignal({ left: props.open.x, top: props.open.y });
  onMount(() => {
    if (!el) return;
    const r = el.getBoundingClientRect();
    const left = Math.max(8, Math.min(props.open.x, innerWidth - r.width - 8));
    const top = props.open.y + r.height > innerHeight - 8 ? Math.max(8, props.open.above - r.height) : props.open.y;
    setPos({ left, top });
    el.querySelector<HTMLButtonElement>("button.item")?.focus();
    const away = (e: PointerEvent) => {
      if (el && !el.contains(e.target as Node)) closeMenu();
    };
    let typed = "";
    let typedAt = 0;
    const keys = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        closeMenu();
        return;
      }
      const items = [...(el?.querySelectorAll<HTMLButtonElement>("button.item") ?? [])];
      // Typing the first letters of an entry goes to it.
      if (e.key.length === 1 && /\S/.test(e.key) && !e.ctrlKey && !e.metaKey) {
        e.preventDefault();
        e.stopPropagation();
        typed = (Date.now() - typedAt < 700 ? typed : "") + e.key.toLowerCase();
        typedAt = Date.now();
        items.find((b) => (b.querySelector("span")?.firstChild?.textContent ?? "").toLowerCase().startsWith(typed))?.focus();
        return;
      }
      if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
      e.preventDefault();
      const at = items.indexOf(document.activeElement as HTMLButtonElement);
      items[(at + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
    };
    setTimeout(() => addEventListener("pointerdown", away, true));
    addEventListener("keydown", keys, true);
    addEventListener("resize", closeMenu);
    onCleanup(() => {
      removeEventListener("pointerdown", away, true);
      removeEventListener("keydown", keys, true);
      removeEventListener("resize", closeMenu);
    });
  });
  return (
    <div class="menu" role="menu" ref={el} style={{ left: `${pos().left}px`, top: `${pos().top}px` }}>
      <For each={props.open.entries}>
        {(e) =>
          e === "rule" ? (
            <div class="rule" />
          ) : isItem(e) ? (
            <button
              class="item"
              classList={{ danger: e.danger, on: e.on }}
              role="menuitem"
              onClick={() => {
                closeMenu();
                e.run();
              }}
            >
              <Show when={e.icon}>{(name) => <Icon name={name()} />}</Show>
              <Show when={e.swatch}>{(c) => <i class="chip" style={{ background: c() }} />}</Show>
              <span>
                {e.label}
                <Show when={e.sub}>
                  <span class="sub">{e.sub}</span>
                </Show>
              </span>
              <Show when={e.hint}>
                <small>{e.hint}</small>
              </Show>
            </button>
          ) : (
            <div class="head label">{e.head}</div>
          )
        }
      </For>
    </div>
  );
}

export function MenuLayer() {
  return (
    <Show when={open()} keyed>
      {(o) => <Panel open={o} />}
    </Show>
  );
}
