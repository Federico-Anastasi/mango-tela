// Undo and redo over the whole source: every gesture and every pause in typing is one step.

export interface Snapshot {
  source: string;
  line: number | null;
}

/** Typing that goes on within this many milliseconds is one step. */
const TYPING = 1000;

export class History {
  private past: Snapshot[] = [];
  private future: Snapshot[] = [];
  private lastTyping = -Infinity;

  /** Keeps `before`, the state a change is about to leave; typing joins the step it continues. */
  record(before: Snapshot, typing: boolean, now: number): void {
    const continues = typing && now - this.lastTyping < TYPING;
    this.lastTyping = typing ? now : -Infinity;
    if (continues) return;
    if (this.past.at(-1)?.source === before.source) return;
    this.past.push(before);
    if (this.past.length > 500) this.past.shift();
    this.future = [];
  }

  undo(current: Snapshot): Snapshot | null {
    const back = this.past.pop();
    if (!back) return null;
    this.future.push(current);
    this.lastTyping = -Infinity;
    return back;
  }

  redo(current: Snapshot): Snapshot | null {
    const forward = this.future.pop();
    if (!forward) return null;
    this.past.push(current);
    this.lastTyping = -Infinity;
    return forward;
  }

  get canUndo(): boolean {
    return this.past.length > 0;
  }

  get canRedo(): boolean {
    return this.future.length > 0;
  }

  clear(): void {
    this.past = [];
    this.future = [];
    this.lastTyping = -Infinity;
  }
}
