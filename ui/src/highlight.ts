// The colours of the code: a line of Tela into pieces, each with what it is.

export type Piece = { text: string; kind: "comment" | "string" | "number" | "color" | "keyword" | "element" | "prop" | "plain" };

const KEYWORDS = new Set(["deck", "use", "let", "def", "for", "in", "if", "else", "content", "table", "true", "false", "none"]);

export function pieces(line: string, elements: Set<string>, props: Set<string>): Piece[] {
  const out: Piece[] = [];
  const push = (text: string, kind: Piece["kind"]) => {
    const last = out.at(-1);
    if (last && last.kind === kind && kind === "plain") last.text += text;
    else out.push({ text, kind });
  };
  let i = 0;
  while (i < line.length) {
    const c = line[i] ?? "";
    if (c === "/" && line[i + 1] === "/") {
      push(line.slice(i), "comment");
      break;
    }
    if (c === '"') {
      let j = i + 1;
      while (j < line.length && line[j] !== '"') j += line[j] === "\\" ? 2 : 1;
      push(line.slice(i, j + 1), "string");
      i = j + 1;
      continue;
    }
    if (c === "#") {
      const m = /^#[0-9a-fA-F]{3,8}/.exec(line.slice(i));
      if (m) {
        push(m[0], "color");
        i += m[0].length;
        continue;
      }
    }
    const num = /^\d+(\.\d+)?%?/.exec(line.slice(i));
    if (num && !/[A-Za-z_]/.test(line[i - 1] ?? "")) {
      push(num[0], "number");
      i += num[0].length;
      continue;
    }
    const id = /^[A-Za-z_][A-Za-z0-9_]*/.exec(line.slice(i));
    if (id) {
      const w = id[0];
      const first = line.slice(0, i).trim() === "";
      const kind = KEYWORDS.has(w) ? "keyword" : first && elements.has(w) ? "element" : props.has(w) && !first ? "prop" : "plain";
      push(w, kind);
      i += w.length;
      continue;
    }
    push(c, "plain");
    i += 1;
  }
  return out;
}
