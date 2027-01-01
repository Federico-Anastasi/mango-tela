//! The editor's gestures as changes to the source. Each one rewrites the lines it touches, the way a person would, and
//! leaves the rest of the file as it was written: the source stays the truth, and stays readable.

use crate::props;
use crate::syntax::quote;

/// Words that start a statement that is not an element.
const KEYWORDS: &[&str] = &["deck", "use", "let", "def", "for", "if", "else", "content"];
/// Top-level statements that make no slide: a slide does not move past them.
const SETTINGS: &[&str] = &["deck", "use", "let", "def"];

/// The source after a gesture, and the line to select in it, from 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Edited {
    pub source: String,
    pub line: usize,
}

/// What an element line says: its name, the values written before its properties, and its properties as written.
#[derive(Debug, Clone, PartialEq)]
pub struct Inspected {
    pub head: String,
    pub args: Vec<Arg>,
    pub props: Vec<(String, String)>,
}

/// A value on the call of an element or a definition; `name` when it is given by name.
#[derive(Debug, Clone, PartialEq)]
pub struct Arg {
    pub name: Option<String>,
    pub text: String,
}

/// The notes a slide holds in its own lines: `text` as one may edit it, paragraphs apart by an empty line.
#[derive(Debug, Clone, PartialEq)]
pub struct Notes {
    pub text: String,
    /// Notes the editor cannot rewrite: made from values, or written elsewhere. Their lines, from 1.
    pub fixed: Vec<usize>,
}

type Range = (usize, usize);

/// The words of a line's code, as byte ranges, and where the code ends: a text in quotes and a group in brackets are
/// part of one word, and a comment is not code.
fn words(code: &str) -> Vec<Range> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        while i < b.len() && b[i] == b' ' {
            i += 1;
        }
        if i >= b.len() || code[i..].starts_with("//") {
            return out;
        }
        let start = i;
        while i < b.len() && b[i] != b' ' {
            i = match b[i] {
                b'"' => skip_string(b, i),
                b'(' | b'[' => skip_group(b, i),
                _ => i + 1,
            };
        }
        out.push((start, i));
    }
}

fn skip_string(b: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return j + 1,
            b'{' => j = skip_braces(b, j),
            _ => j += 1,
        }
    }
    b.len()
}

fn skip_braces(b: &[u8], i: usize) -> usize {
    let mut depth = 0;
    let mut j = i;
    while j < b.len() {
        match b[j] {
            b'"' => {
                j = skip_string(b, j);
                continue;
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return j + 1;
                }
            }
            _ => {}
        }
        j += 1;
    }
    b.len()
}

fn skip_group(b: &[u8], i: usize) -> usize {
    let mut depth = 0;
    let mut j = i;
    while j < b.len() {
        match b[j] {
            b'"' => {
                j = skip_string(b, j);
                continue;
            }
            b'(' | b'[' => depth += 1,
            b')' | b']' => {
                depth -= 1;
                if depth == 0 {
                    return j + 1;
                }
            }
            _ => {}
        }
        j += 1;
    }
    b.len()
}

/// A line split into its parts, with byte ranges into the whole line.
struct Parsed {
    head: Range,
    args: Vec<(Option<Range>, Range)>,
    props: Vec<(Range, Vec<Range>)>,
}

fn parse(line: &str, params: &[String]) -> Option<Parsed> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let ws: Vec<Range> = words(&line[indent..]).into_iter().map(|(a, b)| (a + indent, b + indent)).collect();
    let (&head, rest) = ws.split_first()?;
    let name = &line[head.0..head.1];
    if KEYWORDS.contains(&name) || !name.starts_with(|c: char| c.is_alphabetic() || c == '_') {
        return None;
    }
    let mut p = Parsed { head, args: Vec::new(), props: Vec::new() };
    let mut i = 0;
    while i < rest.len() {
        let w = &line[rest[i].0..rest[i].1];
        let open = p.props.last().map(|(n, vals)| (props::prop(&line[n.0..n.1]).map_or(0, |d| d.min), vals.len()));
        let needs_value = open.is_some_and(|(min, have)| have < min);
        if props::prop(w).is_some() && !needs_value {
            p.props.push((rest[i], Vec::new()));
        } else if let Some((_, vals)) = p.props.last_mut() {
            vals.push(rest[i]);
        } else if params.iter().any(|n| n == w) && i + 1 < rest.len() {
            p.args.push((Some(rest[i]), rest[i + 1]));
            i += 1;
        } else {
            p.args.push((None, rest[i]));
        }
        i += 1;
    }
    Some(p)
}

/// The source as lines, and the line ending it was written with.
struct Doc {
    lines: Vec<String>,
    crlf: bool,
}

impl Doc {
    fn new(source: &str) -> Self {
        let crlf = source.contains("\r\n");
        Doc { lines: source.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect(), crlf }
    }

    fn text(&self) -> String {
        self.lines.join(if self.crlf { "\r\n" } else { "\n" })
    }

    /// The line at a number from 1, if it is one.
    fn at(&self, line: usize) -> Result<usize, String> {
        (line >= 1 && line <= self.lines.len()).then(|| line - 1).ok_or_else(|| format!("there is no line {line}"))
    }

    fn blank(&self, i: usize) -> bool {
        self.lines[i].trim().is_empty()
    }

    fn comment(&self, i: usize) -> bool {
        self.lines[i].trim_start().starts_with("//")
    }

    fn indent(&self, i: usize) -> usize {
        let l = &self.lines[i];
        l.len() - l.trim_start_matches(' ').len()
    }

    fn head(&self, i: usize) -> &str {
        let l = self.lines[i].trim_start();
        let end = l.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(l.len());
        &l[..end]
    }

    /// The end of the block of line `i`: the lines under it, deeper, with an `else` after an `if`; blank lines at its
    /// end are not part of it.
    fn end(&self, i: usize) -> usize {
        let mut last = i;
        let mut j = i + 1;
        while j < self.lines.len() {
            if self.blank(j) {
                j += 1;
                continue;
            }
            if self.indent(j) > self.indent(i) {
                last = j;
            } else if self.indent(j) == self.indent(i) && self.head(j) == "else" && matches!(self.head(i), "if" | "else") {
                return self.end(j);
            } else {
                break;
            }
            j += 1;
        }
        last + 1
    }

    /// Where the unit of line `i` starts: the comment lines right above it belong to it.
    fn start(&self, i: usize) -> usize {
        let mut s = i;
        while s > 0 && self.comment(s - 1) && self.indent(s - 1) == self.indent(i) {
            s -= 1;
        }
        s
    }

    /// The indentation of the lines a block holds: as they are written, or two spaces in.
    fn child_indent(&self, i: usize) -> usize {
        (i + 1..self.end(i)).find(|&j| !self.blank(j)).map_or(self.indent(i) + 2, |j| self.indent(j))
    }

    /// The line `i` sits in, if it is not at the top level.
    fn parent(&self, i: usize) -> Option<usize> {
        (0..i).rev().find(|&j| !self.blank(j) && !self.comment(j) && self.indent(j) < self.indent(i))
    }

    /// The statements next to line `i`, in order: those of its parent, or the slides of the top level.
    fn siblings(&self, i: usize) -> Vec<usize> {
        let indent = self.indent(i);
        let (from, to) = match self.parent(i) {
            Some(p) => (p + 1, self.end(p)),
            None => (0, self.lines.len()),
        };
        let mut out = Vec::new();
        let mut j = from;
        while j < to {
            if !self.blank(j) && !self.comment(j) && self.indent(j) == indent && self.head(j) != "else" {
                if indent > 0 || !SETTINGS.contains(&self.head(j)) {
                    out.push(j);
                }
                j = self.end(j);
            } else {
                j += 1;
            }
        }
        out
    }

    fn element(&self, line: usize) -> Result<usize, String> {
        let i = self.at(line)?;
        if self.blank(i) || self.comment(i) || KEYWORDS.contains(&self.head(i)) {
            return Err(format!("line {line} is not an element"));
        }
        Ok(i)
    }

    fn done(self, i: usize) -> Edited {
        Edited { source: self.text(), line: i + 1 }
    }
}

/// The line that `line` is written under, by its indent; `None` at the top level.
pub fn written_under(source: &str, line: usize) -> Option<usize> {
    let doc = Doc::new(source);
    doc.at(line).ok().and_then(|i| doc.parent(i)).map(|p| p + 1)
}

/// What the element on `line` says. `params` names the values of the definition it calls, if it calls one.
pub fn inspect(source: &str, line: usize, params: &[String]) -> Option<Inspected> {
    let doc = Doc::new(source);
    let l = &doc.lines[doc.at(line).ok()?];
    let p = parse(l, params)?;
    let s = |r: Range| l[r.0..r.1].to_string();
    Some(Inspected {
        head: s(p.head),
        args: p.args.iter().map(|(n, v)| Arg { name: n.map(s), text: s(*v) }).collect(),
        props: p.props.iter().map(|(n, vals)| (s(*n), vals.first().map_or(String::new(), |f| l[f.0..vals[vals.len() - 1].1].to_string()))).collect(),
    })
}

/// The text written after the property `name` on `line`, when it is written.
pub fn prop_text(source: &str, line: usize, name: &str) -> Option<String> {
    inspect(source, line, &[])?.props.into_iter().find(|(n, _)| n == name).map(|(_, v)| v)
}

fn one_line(value: &str) -> Result<(), String> {
    if value.contains('\n') || value.contains("//") {
        return Err(String::from("a value fits on its line, with no comment"));
    }
    Ok(())
}

/// Writes a property on an element: `Some("")` writes the name alone (a property such as `italic`), `None` takes it off.
pub fn set_prop(source: &str, line: usize, name: &str, value: Option<&str>) -> Result<Edited, String> {
    if props::prop(name).is_none() {
        return Err(format!("`{name}` is not a property"));
    }
    let mut doc = Doc::new(source);
    let i = doc.element(line)?;
    let l = doc.lines[i].clone();
    let p = parse(&l, &[]).ok_or_else(|| format!("line {line} is not an element"))?;
    let written = value.map(|v| v.trim()).map(|v| if v.is_empty() { name.to_string() } else { format!("{name} {v}") });
    if let Some(v) = value {
        one_line(v)?;
    }
    let found = p.props.iter().find(|(n, _)| &l[n.0..n.1] == name);
    let new = match (found, written) {
        (Some((n, vals)), Some(w)) => format!("{}{w}{}", &l[..n.0], &l[vals.last().map_or(n.1, |v| v.1)..]),
        (Some((n, vals)), None) => {
            let from = l[..n.0].trim_end_matches(' ').len();
            format!("{}{}", &l[..from], &l[vals.last().map_or(n.1, |v| v.1)..])
        }
        (None, Some(w)) => {
            let end = p.props.last().map(|(n, vals)| vals.last().map_or(n.1, |v| v.1)).or(p.args.last().map(|a| a.1.1)).unwrap_or(p.head.1);
            format!("{} {w}{}", &l[..end], &l[end..])
        }
        (None, None) => l.clone(),
    };
    doc.lines[i] = new;
    Ok(doc.done(i))
}

/// Writes a value of a call: the one at `index` among those written in order, or the one called `name`, added when
/// it is not written yet.
pub fn set_arg(source: &str, line: usize, index: usize, name: Option<&str>, value: &str, params: &[String]) -> Result<Edited, String> {
    one_line(value)?;
    let mut doc = Doc::new(source);
    let i = doc.element(line)?;
    let l = doc.lines[i].clone();
    let p = parse(&l, params).ok_or_else(|| format!("line {line} is not an element"))?;
    let target = match name {
        Some(n) => p.args.iter().find(|(k, _)| k.is_some_and(|k| &l[k.0..k.1] == n)).map(|a| a.1),
        None => p.args.iter().filter(|(k, _)| k.is_none()).nth(index).map(|a| a.1),
    };
    doc.lines[i] = match (target, name) {
        (Some(r), _) => format!("{}{value}{}", &l[..r.0], &l[r.1..]),
        (None, Some(n)) => {
            let end = p.args.last().map_or(p.head.1, |a| a.1.1);
            format!("{} {n} {value}{}", &l[..end], &l[end..])
        }
        (None, None) => return Err(format!("line {line} has no value {}", index + 1)),
    };
    Ok(doc.done(i))
}

/// The characters of a text in quotes as one edits them: the words as they read, with `*` for emphasis. A backslash is
/// itself, except before `*`, a space or another backslash, where `\*` is a star, `\ ` a space that does not break and
/// `\\` a backslash. A quote, a brace or a line break is just itself.
fn editable(literal: &str) -> String {
    let inner = &literal[1..literal.len() - 1];
    // Each character as it reads, and whether the editor writes it with its backslash.
    let mut read: Vec<(char, bool)> = Vec::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        read.push(match (c, if c == '\\' { chars.next() } else { None }) {
            ('\\', Some('n')) => ('\n', false),
            ('\\', Some(e @ ('"' | '{' | '}' | '\\'))) => (e, false),
            ('\\', Some(e)) => (e, true),
            ('\\', None) => ('\\', false),
            _ => (c, false),
        });
    }
    let mut out = String::new();
    for (i, &(c, kept)) in read.iter().enumerate() {
        let before_escape = read.get(i + 1).is_some_and(|&(next, kept)| kept || matches!(next, '*' | ' ' | '\\'));
        if kept || (c == '\\' && before_escape) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The text in quotes for words as `editable` gives them: what the language reads in its own way is escaped, the marks
/// of emphasis and the escapes the editor keeps are written as they are.
fn requote(edited: &str) -> String {
    let mut out = String::from('"');
    let mut chars = edited.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek().is_some_and(|e| matches!(e, '*' | ' ' | '\\')) => {
                out.push('\\');
                out.extend(chars.next());
            }
            '\\' | '"' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A text as it is compared to find it on its line: no stars, spaces as one, any case.
fn fold(s: &str) -> String {
    s.replace('*', "").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Words as one edits them (see `editable`), as they read on the slide: no emphasis marks, no escapes.
fn plain(edited: &str) -> String {
    let mut out = String::new();
    let mut chars = edited.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek().is_some_and(|e| matches!(e, '*' | ' ' | '\\')) => out.extend(chars.next()),
            '*' => {}
            _ => out.push(c),
        }
    }
    fold(&out)
}

/// The text in quotes on `line` that reads as `shown` on the slide.
fn find_text(l: &str, shown: &str) -> Option<Range> {
    let want = fold(shown);
    let indent = l.len() - l.trim_start_matches(' ').len();
    words(&l[indent..]).into_iter().map(|(a, b)| (a + indent, b + indent)).find(|&(a, b)| {
        let w = &l[a..b];
        w.len() >= 2 && w.starts_with('"') && w.ends_with('"') && !has_value(w) && plain(&editable(w)) == want
    })
}

/// Whether a text in quotes takes a value in braces.
fn has_value(literal: &str) -> bool {
    let mut chars = literal.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => _ = chars.next(),
            '{' => return true,
            _ => {}
        }
    }
    false
}

/// The words of the text that reads as `shown`, as one edits them, when the line writes them in quotes.
pub fn text_of(source: &str, line: usize, shown: &str) -> Option<String> {
    let doc = Doc::new(source);
    let l = &doc.lines[doc.at(line).ok()?];
    find_text(l, shown).map(|(a, b)| editable(&l[a..b]))
}

/// Rewrites the text that reads as `shown` with `words`, as one edits them (see `text_of`).
pub fn set_text(source: &str, line: usize, shown: &str, words: &str) -> Result<Edited, String> {
    let mut doc = Doc::new(source);
    let i = doc.at(line)?;
    let l = doc.lines[i].clone();
    let Some((a, b)) = find_text(&l, shown) else {
        return Err(format!("this text is made from values: change it in the code, on line {line}"));
    };
    doc.lines[i] = format!("{}{}{}", &l[..a], requote(words), &l[b..]);
    Ok(doc.done(i))
}

/// Takes an element off, with what it holds and the comments right above it.
pub fn delete(source: &str, line: usize) -> Result<Edited, String> {
    let mut doc = Doc::new(source);
    let i = doc.element(line)?;
    let (s, e) = (doc.start(i), doc.end(i));
    let before = doc.siblings(i).into_iter().rfind(|&j| j < i);
    let parent = doc.parent(i);
    doc.lines.drain(s..e);
    if s < doc.lines.len() && doc.blank(s) && (s == 0 || doc.blank(s - 1)) {
        doc.lines.remove(s);
    }
    let select = before.or(parent).unwrap_or(0).min(doc.lines.len().saturating_sub(1));
    Ok(doc.done(select))
}

/// How far, in pixels, a copy of an element placed with `at` is shifted right and down.
const COPY_OFFSET: f64 = 40.0;

/// A copy of an element right after it; the copy is selected.
pub fn duplicate(source: &str, line: usize) -> Result<Edited, String> {
    let mut doc = Doc::new(source);
    let i = doc.element(line)?;
    let (s, e) = (doc.start(i), doc.end(i));
    let mut copy: Vec<String> = doc.lines[s..e].to_vec();
    // Out of the flow, the copy would sit exactly on the original. In a plot `at` is in data units: nothing to shift by.
    let in_plot = std::iter::successors(doc.parent(i), |&j| doc.parent(j)).any(|j| doc.head(j) == "plot");
    if let Some(p) = parse(&doc.lines[i], &[]).filter(|_| !in_plot)
        && let Some((_, values)) = p.props.iter().find(|(n, _)| &doc.lines[i][n.0..n.1] == "at")
    {
        let l = &doc.lines[i];
        let mut shifted = l[..values[0].0].to_string();
        for (k, v) in values.iter().enumerate() {
            let value = &l[v.0..v.1];
            shifted.push_str(&match value.parse::<f64>() {
                Ok(n) => format!("{}", n + COPY_OFFSET),
                Err(_) => format!("({value} + {COPY_OFFSET})"),
            });
            shifted.push_str(&l[v.1..values.get(k + 1).map_or(v.1, |next| next.0)]);
        }
        shifted.push_str(&l[values[values.len() - 1].1..]);
        copy[i - s] = shifted;
    }
    let top = doc.indent(i) == 0;
    if top {
        copy.insert(0, String::new());
    }
    let at = e + usize::from(top) + (i - s);
    doc.lines.splice(e..e, copy);
    Ok(doc.done(at))
}

/// Moves an element past `steps` of the elements next to it: up when negative. At the top level, slides move past
/// slides, and the settings stay where they are.
pub fn move_by(source: &str, line: usize, steps: isize) -> Result<Edited, String> {
    let mut doc = Doc::new(source);
    let mut i = doc.element(line)?;
    for _ in 0..steps.unsigned_abs() {
        let sib = doc.siblings(i);
        let k = sib.iter().position(|&j| j == i).ok_or("this element has no place to move")?;
        let other = if steps < 0 { k.checked_sub(1) } else { Some(k + 1).filter(|&n| n < sib.len()) };
        let Some(other) = other.map(|n| sib[n]) else { break };
        let (first, second) = if steps < 0 { (other, i) } else { (i, other) };
        let a = (doc.start(first), doc.end(first));
        let b = (doc.start(second), doc.end(second));
        let mut out: Vec<String> = doc.lines[..a.0].to_vec();
        out.extend_from_slice(&doc.lines[b.0..b.1]);
        out.extend_from_slice(&doc.lines[a.1..b.0]);
        let moved_first = out.len();
        out.extend_from_slice(&doc.lines[a.0..a.1]);
        out.extend_from_slice(&doc.lines[b.1..]);
        i = if steps < 0 { a.0 + (i - b.0) } else { moved_first + (i - a.0) };
        doc.lines = out;
    }
    Ok(doc.done(i))
}

/// Where an element goes, next to another one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    Before,
    After,
    /// At the end of what it holds.
    Inside,
}

/// Moves an element, with what it holds and the comments right above it, next to the element on `target`, at the
/// indent of its new place. What moved is selected.
pub fn relocate(source: &str, line: usize, target: usize, spot: Spot) -> Result<Edited, String> {
    let mut doc = Doc::new(source);
    let i = doc.element(line)?;
    let t = doc.element(target)?;
    let (s, e) = (doc.start(i), doc.end(i));
    if t == i {
        return Ok(doc.done(i));
    }
    if (s..e).contains(&t) {
        return Err(String::from("an element cannot go inside itself"));
    }
    if doc.indent(i) == 0 {
        return Err(String::from("a slide moves among the slides, on the left"));
    }
    if spot == Spot::Inside && props::element(doc.head(t)).is_some_and(|x| !x.holds) {
        return Err(format!("a {} holds nothing", doc.head(t)));
    }
    if spot != Spot::Inside && doc.indent(t) == 0 {
        return Err(String::from("only slides stand at the top level: put it inside one"));
    }
    let (at, indent) = match spot {
        Spot::Before => (doc.start(t), doc.indent(t)),
        Spot::After => (doc.end(t), doc.indent(t)),
        Spot::Inside => (doc.end(t), doc.child_indent(t)),
    };
    let from = doc.indent(i);
    let block: Vec<String> = doc.lines[s..e].iter().map(|l| if l.trim().is_empty() { String::new() } else { format!("{}{}", " ".repeat(indent), &l[from..]) }).collect();
    doc.lines.drain(s..e);
    let at = if at > s { at - (e - s) } else { at };
    doc.lines.splice(at..at, block);
    let moved = at + (i - s);
    let takes: &[&str] = match doc.parent(moved).map(|p| doc.head(p)) {
        Some("column" | "slide") => &["left", "center", "right", "stretch"],
        Some("row") => &["top", "middle", "bottom", "stretch"],
        _ => return Ok(doc.done(moved)),
    };
    let edited = doc.done(moved);
    Ok(Edited { source: drop_foreign_place(edited.source, edited.line, takes)?, line: edited.line })
}

/// A column places its children only sideways and a row only up or down: a place the new parent does not take goes.
fn drop_foreign_place(source: String, line: usize, takes: &[&str]) -> Result<String, String> {
    match prop_text(&source, line, "place") {
        Some(v) if !takes.contains(&v.trim()) => Ok(set_prop(&source, line, "place", None)?.source),
        _ => Ok(source),
    }
}

/// Which side of another element one goes to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Left,
    Right,
    Above,
    Below,
}

/// Moves an element next to the element on `target`, on `side`, and holds the two in a new row (left, right) or column
/// (above, below) standing where the target stood. What moved is selected.
pub fn beside(source: &str, line: usize, target: usize, side: Side) -> Result<Edited, String> {
    let mut doc = Doc::new(source);
    let i = doc.element(line)?;
    let t = doc.element(target)?;
    let (s, e) = (doc.start(i), doc.end(i));
    let (ts, te) = (doc.start(t), doc.end(t));
    if t == i || (s..e).contains(&t) || (ts..te).contains(&i) {
        return Err(String::from("an element goes beside another one, not inside it or around it"));
    }
    if doc.indent(i) == 0 || doc.indent(t) == 0 {
        return Err(String::from("only slides stand at the top level: put it inside one"));
    }
    let (from, at) = (doc.indent(i), doc.indent(t));
    let moved: Vec<String> = doc.lines[s..e].iter().map(|l| if l.trim().is_empty() { String::new() } else { format!("{}{}", " ".repeat(at + 2), &l[from..]) }).collect();
    let stays: Vec<String> = doc.lines[ts..te].iter().map(|l| if l.trim().is_empty() { String::new() } else { format!("  {l}") }).collect();
    let across = matches!(side, Side::Left | Side::Right);
    let first = matches!(side, Side::Left | Side::Above);
    let (moved_len, stays_len) = (moved.len(), stays.len());
    let mut block = vec![format!("{}{}", " ".repeat(at), if across { "row valign middle" } else { "column" })];
    let (a, b) = if first { (moved, stays) } else { (stays, moved) };
    block.extend(a);
    block.extend(b);
    let (moved_at, stays_at) = if first { (1, 1 + moved_len) } else { (1 + stays_len, 1) };
    // The target's block is replaced first when it comes after the element, so the element's lines keep their places.
    let new_at = if ts > s {
        doc.lines.splice(ts..te, block);
        doc.lines.drain(s..e);
        ts - (e - s)
    } else {
        doc.lines.drain(s..e);
        doc.lines.splice(ts..te, block);
        ts
    };
    let (moved_line, stays_line) = (new_at + moved_at + (i - s), new_at + stays_at + (t - ts));
    let takes: &[&str] = if across { &["top", "middle", "bottom", "stretch"] } else { &["left", "center", "right", "stretch"] };
    let mut source = doc.text();
    for l in [moved_line, stays_line] {
        source = drop_foreign_place(source, l + 1, takes)?;
    }
    Ok(Edited { source, line: moved_line + 1 })
}

/// Writes `snippet` (lines indented from 0) inside the element on `line`, after what it holds, or after it; with no
/// line, at the end of the file. The first line written is selected.
pub fn insert(source: &str, line: Option<usize>, inside: bool, snippet: &str) -> Result<Edited, String> {
    let mut doc = Doc::new(source);
    let (at, indent, top) = match line {
        Some(l) => {
            let i = doc.element(l)?;
            if inside {
                if props::element(doc.head(i)).is_some_and(|e| !e.holds) {
                    return Err(format!("a {} holds nothing", doc.head(i)));
                }
                (doc.end(i), doc.child_indent(i), false)
            } else {
                (doc.end(i), doc.indent(i), doc.indent(i) == 0)
            }
        }
        None => {
            let last = (0..doc.lines.len()).rev().find(|&j| !doc.blank(j)).map_or(0, |j| j + 1);
            (last, 0, last > 0)
        }
    };
    let mut lines: Vec<String> = snippet.lines().map(|s| if s.trim().is_empty() { String::new() } else { format!("{}{s}", " ".repeat(indent)) }).collect();
    if lines.is_empty() {
        return Err(String::from("nothing to write"));
    }
    if top {
        lines.insert(0, String::new());
    }
    let first = at + usize::from(top);
    doc.lines.splice(at..at, lines);
    if line.is_none() && doc.lines.last().is_some_and(|l| !l.is_empty()) {
        doc.lines.push(String::new());
    }
    Ok(doc.done(first))
}

/// The notes text of one `notes` line, if it is written as plain words in quotes.
fn plain_notes(l: &str) -> Option<String> {
    let p = parse(l, &[])?;
    let w = &l[p.head.0..p.head.1];
    let [(None, r)] = p.args.as_slice() else { return None };
    let lit = &l[r.0..r.1];
    (w == "notes" && p.props.is_empty() && lit.len() >= 2 && lit.starts_with('"') && lit.ends_with('"') && !has_value(lit)).then(|| read_quoted(lit))
}

/// The characters a text in quotes stands for.
fn read_quoted(literal: &str) -> String {
    let mut out = String::new();
    let mut chars = literal[1..literal.len() - 1].chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some(' ') => out.push('\u{a0}'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// The `notes` lines right under the slide on `line`.
fn notes_lines(doc: &Doc, i: usize) -> Vec<usize> {
    let indent = doc.child_indent(i);
    (i + 1..doc.end(i)).filter(|&j| !doc.blank(j) && doc.indent(j) == indent && doc.head(j) == "notes").collect()
}

/// What the slide on `line` says in its own `notes` lines.
pub fn notes_of(source: &str, line: usize) -> Result<Notes, String> {
    let doc = Doc::new(source);
    let i = doc.element(line)?;
    let mut paragraphs = Vec::new();
    let mut fixed = Vec::new();
    for j in notes_lines(&doc, i) {
        match plain_notes(&doc.lines[j]) {
            Some(t) => paragraphs.push(t),
            None => fixed.push(j + 1),
        }
    }
    Ok(Notes { text: paragraphs.join("\n\n"), fixed })
}

/// Writes the notes of the slide on `line`: a `notes` line for each paragraph, where its notes were, or right under the
/// slide line. Notes made from values stay as they are.
pub fn set_notes(source: &str, line: usize, text: &str) -> Result<Edited, String> {
    let mut doc = Doc::new(source);
    let i = doc.element(line)?;
    let indent = doc.child_indent(i);
    let plain: Vec<usize> = notes_lines(&doc, i).into_iter().filter(|&j| plain_notes(&doc.lines[j]).is_some()).collect();
    let at = plain.first().copied().unwrap_or(i + 1);
    let normal = text.replace("\r\n", "\n");
    let paragraphs: Vec<String> = normal.split("\n\n").map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    for &j in plain.iter().rev() {
        doc.lines.remove(j);
    }
    let lines: Vec<String> = paragraphs.iter().map(|p| format!("{}notes {}", " ".repeat(indent), quote(p))).collect();
    doc.lines.splice(at..at, lines);
    Ok(doc.done(i))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DECK: &str = "use \"brand.tela\"

// 1 Cover
slide padding 100 fill navy
  text \"ruta\" size 300 weight 900 // the wordmark
  row gap 24
    text \"Seed round\" color steel
    text \"Lucía, Tomás\"

// 2 Problem
slide padding 100 gap 56
  title \"A broker matches *40* loads a day.\"
  figure \"40\" \"loads\" navy big 110
";

    fn line_of(src: &str, starts: &str) -> usize {
        src.lines().position(|l| l.trim_start().starts_with(starts)).expect(starts) + 1
    }

    #[test]
    fn a_line_is_read_as_its_name_its_values_and_its_properties() {
        let i = inspect(DECK, 5, &[]).unwrap();
        assert_eq!(i.head, "text");
        assert_eq!(i.args, [Arg { name: None, text: "\"ruta\"".into() }]);
        assert_eq!(i.props, [("size".into(), "300".into()), ("weight".into(), "900".into())]);
        let call = inspect(DECK, line_of(DECK, "figure"), &["value".into(), "label".into(), "big".into()]).unwrap();
        assert_eq!(call.args.iter().map(|a| (a.name.as_deref(), a.text.as_str())).collect::<Vec<_>>(), [(None, "\"40\""), (None, "\"loads\""), (None, "navy"), (Some("big"), "110")]);
        let groups = inspect("  rect w (i / 7 * 100)% fill if(i == 8, orange, navy) stroke alpha(\"x y\", 0.5) 3\n", 1, &[]).unwrap();
        assert_eq!(groups.props, [("w".into(), "(i / 7 * 100)%".into()), ("fill".into(), "if(i == 8, orange, navy)".into()), ("stroke".into(), "alpha(\"x y\", 0.5) 3".into())]);
        assert!(inspect(DECK, 1, &[]).is_none(), "use is not an element");
        let quoted = inspect("text \"a {fmt(x, \"0\")} b\" size 20\n", 1, &[]).unwrap();
        assert_eq!(quoted.props, [("size".into(), "20".into())], "a text in quotes holds quotes in its braces");
    }

    #[test]
    fn a_property_is_changed_added_and_taken_off_on_its_line_only() {
        let e = set_prop(DECK, 5, "size", Some("240")).unwrap();
        assert!(e.source.contains("  text \"ruta\" size 240 weight 900 // the wordmark\n"), "{}", e.source);
        assert_eq!(e.source.lines().count(), DECK.lines().count());
        let e = set_prop(DECK, 5, "color", Some("#FF6A13")).unwrap();
        assert!(e.source.contains("  text \"ruta\" size 300 weight 900 color #FF6A13 // the wordmark\n"), "{}", e.source);
        let e = set_prop(DECK, 5, "weight", None).unwrap();
        assert!(e.source.contains("  text \"ruta\" size 300 // the wordmark\n"), "{}", e.source);
        let e = set_prop(DECK, 5, "italic", Some("")).unwrap();
        assert!(e.source.contains("weight 900 italic // the"), "{}", e.source);
        let e = set_prop(&set_prop(DECK, 5, "italic", Some("")).unwrap().source, 5, "italic", None).unwrap();
        assert_eq!(e.source, DECK);
        assert!(set_prop(DECK, 5, "colour", Some("red")).is_err());
        assert!(set_prop(DECK, 5, "fill", Some("red // x")).is_err());
        let crlf = DECK.replace('\n', "\r\n");
        assert_eq!(set_prop(&crlf, 5, "size", Some("240")).unwrap().source, set_prop(DECK, 5, "size", Some("240")).unwrap().source.replace('\n', "\r\n"), "the line endings stay");
    }

    #[test]
    fn a_value_of_a_call_is_rewritten_by_place_or_by_name() {
        let params = ["value".to_string(), "label".to_string(), "tint".to_string(), "big".to_string()];
        let l = line_of(DECK, "figure");
        let e = set_arg(DECK, l, 1, None, "\"loads a day\"", &params).unwrap();
        assert!(e.source.contains("  figure \"40\" \"loads a day\" navy big 110\n"), "{}", e.source);
        let e = set_arg(DECK, l, 0, Some("big"), "90", &params).unwrap();
        assert!(e.source.contains("navy big 90\n"));
        let e = set_arg(DECK, line_of(DECK, "title"), 0, Some("tint"), "steel", &params).unwrap();
        assert!(e.source.contains("  title \"A broker matches *40* loads a day.\" tint steel\n"), "{}", e.source);
    }

    #[test]
    fn a_text_is_found_by_what_it_shows_and_rewritten_in_quotes() {
        let l = line_of(DECK, "title");
        assert_eq!(text_of(DECK, l, "A broker matches 40 loads a day.").as_deref(), Some("A broker matches *40* loads a day."), "the marks of emphasis stay");
        let e = set_text(DECK, l, "a broker matches 40 loads a day.", "A broker \"matches\"\n*120* loads").unwrap();
        assert!(e.source.contains("  title \"A broker \\\"matches\\\"\\n*120* loads\"\n"), "{}", e.source);
        let f = line_of(DECK, "figure");
        assert_eq!(text_of(DECK, f, "loads").as_deref(), Some("loads"), "the second text of a call");
        assert!(set_text("slide\n  text \"{n} loads\"\n", 2, "4 loads", "x").unwrap_err().contains("made from values"));
        assert_eq!(text_of("slide\n  text \"Seed round\" upper\n", 2, "SEED ROUND").as_deref(), Some("Seed round"));
    }

    #[test]
    fn what_is_typed_on_the_slide_is_written_so_that_it_reads_back_the_same() {
        let files = std::collections::HashMap::<String, String>::new();
        let typed = ["x {b} c", "a } b", r"c:\new\table", r"two \\ slashes", r"ends with \", r"*em* and \*star\*", "a \"quote\"", "line\nbreak", r"2\ km", "{", r"\{"];
        for typed in typed {
            let e = set_text("slide\n  text \"old\"\n", 2, "old", typed).unwrap();
            let c = crate::compile(&e.source, &files, &mut crate::fonts::FontSet::new());
            assert!(c.diagnostics.is_empty(), "{typed:?} is written as {}: {:?}", e.source, c.diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>());
            let shown = &c.pages[0].outline().1[0].text;
            assert_eq!(text_of(&e.source, 2, shown).as_deref(), Some(typed), "{typed:?} comes back as it was typed, from {}", e.source);
        }
        let e = set_text("slide\n  text \"old\"\n", 2, "old", "x {b} c").unwrap();
        assert_eq!(e.source, "slide\n  text \"x \\{b\\} c\"\n");
        let said = text_of("slide\n  text \"a \\{b\\} \\\\ \\*c \\\"q\\\"\"\n", 2, "a {b} \\ *c \"q\"");
        assert_eq!(said.as_deref(), Some(r#"a {b} \\ \*c "q""#), "braces and quotes read as themselves; the escapes the editor keeps stay");
    }

    #[test]
    fn an_element_is_deleted_duplicated_and_moved_with_what_it_holds() {
        let row = line_of(DECK, "row");
        let e = delete(DECK, row).unwrap();
        assert!(!e.source.contains("Seed round") && e.source.contains("  text \"ruta\""), "{}", e.source);
        assert_eq!(e.line, 5, "the element before it is selected");
        let e = duplicate(DECK, row).unwrap();
        assert_eq!(e.source.matches("Seed round").count(), 2);
        assert_eq!(e.line, row + 3, "the copy is selected");
        let e = move_by(DECK, row, -1).unwrap();
        assert!(e.source.find("row gap 24").unwrap() < e.source.find("text \"ruta\"").unwrap(), "{}", e.source);
        assert_eq!(e.line, 5);
        assert_eq!(move_by(&e.source, e.line, 1).unwrap().source, DECK, "and back");
        assert_eq!(move_by(DECK, row, 1).unwrap().source, DECK, "the last stays last");
    }

    #[test]
    fn an_element_goes_before_after_or_inside_another_at_the_indent_of_its_new_place() {
        let ruta = line_of(DECK, "text \"ruta\"");
        let seed = line_of(DECK, "text \"Seed round\"");
        let row = line_of(DECK, "row");
        let e = relocate(DECK, ruta, seed, Spot::After).unwrap();
        assert!(e.source.contains("  row gap 24\n    text \"Seed round\" color steel\n    text \"ruta\" size 300 weight 900 // the wordmark\n    text \"Lucía, Tomás\"\n"), "{}", e.source);
        assert_eq!(e.source.lines().nth(e.line - 1).map(str::trim_start), Some("text \"ruta\" size 300 weight 900 // the wordmark"), "what moved is selected");
        let e = relocate(DECK, seed, ruta, Spot::Before).unwrap();
        assert!(e.source.contains("slide padding 100 fill navy\n  text \"Seed round\" color steel\n  text \"ruta\""), "{}", e.source);
        assert!(e.source.contains("  row gap 24\n    text \"Lucía, Tomás\"\n"), "{}", e.source);
        let second = line_of(DECK, "slide padding 100 gap 56");
        let e = relocate(DECK, row, second, Spot::Inside).unwrap();
        assert!(e.source.ends_with("  figure \"40\" \"loads\" navy big 110\n  row gap 24\n    text \"Seed round\" color steel\n    text \"Lucía, Tomás\"\n"), "{:?}", e.source);
        assert_eq!(e.source.lines().nth(e.line - 1), Some("  row gap 24"));
        assert!(relocate(DECK, row, seed, Spot::After).unwrap_err().contains("inside itself"));
        assert_eq!(relocate(DECK, seed, seed, Spot::After).unwrap().source, DECK, "onto itself, nothing moves");
        assert!(relocate(DECK, seed, 4, Spot::Before).is_err(), "only slides stand at the top level");
        assert!(relocate("slide\n  rect w 10 h 10\n  text \"a\"\n", 3, 2, Spot::Inside).unwrap_err().contains("holds nothing"));
        let src = "slide\n  row\n    rect w 10 h 10 place middle fill #000\n    rect w 10 h 10 place stretch\n  column\n    text \"a\"\n";
        assert!(relocate(src, 3, 6, Spot::After).unwrap().source.contains("    text \"a\"\n    rect w 10 h 10 fill #000\n"), "a place the new parent does not take is taken off");
        assert!(relocate(src, 4, 6, Spot::After).unwrap().source.contains("    rect w 10 h 10 place stretch\n"), "one it takes stays");
    }

    #[test]
    fn an_element_goes_beside_another_one_in_a_new_row_or_column() {
        let src = "slide
  column
    text \"Big\"
    rect w 10 h 10 place right
    text \"Small\"
";
        let e = beside(src, 4, 3, Side::Right).unwrap();
        assert_eq!(e.source, "slide
  column
    row valign middle
      text \"Big\"
      rect w 10 h 10
    text \"Small\"
");
        assert_eq!(e.line, 5);
        let e = beside(src, 3, 5, Side::Above).unwrap();
        assert_eq!(e.source, "slide
  column
    rect w 10 h 10 place right
    column
      text \"Big\"
      text \"Small\"
");
        assert_eq!(e.line, 5);
        assert!(beside(src, 3, 2, Side::Left).is_err(), "not around what holds it");
    }

    #[test]
    fn a_place_the_new_row_does_not_take_goes_even_under_a_comment() {
        let src = "slide
  column
    // the title
    text \"Big\" place right
    // the box
    rect w 10 h 10 place center
";
        let e = beside(src, 6, 4, Side::Right).unwrap();
        assert_eq!(e.source, "slide
  column
    row valign middle
      // the title
      text \"Big\"
      // the box
      rect w 10 h 10
");
        assert_eq!(e.line, 7);
        let e = beside(src, 4, 6, Side::Above).unwrap();
        assert_eq!(e.source, "slide
  column
    column
      // the title
      text \"Big\" place right
      // the box
      rect w 10 h 10 place center
");
    }

    #[test]
    fn a_copy_of_an_element_placed_with_at_sits_beside_the_original() {
        let deck = "let left = 30\nslide\n  text \"A\" at 100 50 size 20\n  text \"B\" at left 10.5\n  rect at 10 20 60 80 fill #FF0000\n  plot\n    text \"P\" at 3 4\n";
        let copy = |line: usize| duplicate(deck, line).unwrap().source.lines().nth(line).unwrap().to_string();
        assert_eq!(copy(3), "  text \"A\" at 140 90 size 20");
        assert_eq!(copy(4), "  text \"B\" at (left + 40) 50.5");
        assert_eq!(copy(5), "  rect at 50 60 100 120 fill #FF0000", "a box between two points moves whole");
        assert_eq!(copy(7), "    text \"P\" at 3 4", "data units in a plot have no pixel to move by");
        let files = std::collections::HashMap::<String, String>::new();
        let flat = "let left = 30\nslide\n  text \"B\" at left 10.5\n";
        let c = crate::compile(&duplicate(flat, 3).unwrap().source, &files, &mut crate::fonts::FontSet::new());
        assert!(c.diagnostics.is_empty(), "{:?}", c.diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>());
    }

    #[test]
    fn slides_move_and_copy_with_their_comments_and_past_slides_only() {
        let second = line_of(DECK, "slide padding 100 gap 56");
        let e = move_by(DECK, second, -1).unwrap();
        assert!(e.source.starts_with("use \"brand.tela\"\n\n// 2 Problem\nslide padding 100 gap 56\n"), "{}", e.source);
        assert_eq!(e.line, 4);
        assert!(e.source.contains("\n\n// 1 Cover\nslide padding 100 fill navy\n"), "{}", e.source);
        assert_eq!(move_by(&e.source, 4, -1).unwrap().source, e.source, "a slide does not move above the library");
        let e = duplicate(DECK, 4).unwrap();
        assert_eq!(e.source.matches("// 1 Cover\nslide padding 100 fill navy\n").count(), 2);
        assert_eq!(e.source.lines().nth(e.line - 1), Some("slide padding 100 fill navy"));
        let e = delete(DECK, second).unwrap();
        assert!(e.source.ends_with("    text \"Lucía, Tomás\"\n"), "{:?}", e.source);
        let e = delete(DECK, 4).unwrap();
        assert!(e.source.starts_with("use \"brand.tela\"\n\n// 2 Problem\n"), "{:?}", e.source);
    }

    #[test]
    fn new_lines_go_inside_or_after_an_element_or_at_the_end() {
        let row = line_of(DECK, "row");
        let e = insert(DECK, Some(row), true, "rect w 100 h 100").unwrap();
        assert!(e.source.contains("    text \"Lucía, Tomás\"\n    rect w 100 h 100\n\n// 2"), "{}", e.source);
        assert_eq!(e.source.lines().nth(e.line - 1), Some("    rect w 100 h 100"));
        let e = insert(DECK, Some(5), false, "row\n  text \"a\"").unwrap();
        assert!(e.source.contains("weight 900 // the wordmark\n  row\n    text \"a\"\n  row gap 24\n"), "{}", e.source);
        let e = insert(DECK, Some(4), false, "slide\n  text \"New\"").unwrap();
        assert!(e.source.contains("text \"Lucía, Tomás\"\n\nslide\n  text \"New\"\n\n// 2 Problem"), "{}", e.source);
        let e = insert(DECK, None, false, "slide\n  text \"Last\"").unwrap();
        assert!(e.source.ends_with("navy big 110\n\nslide\n  text \"Last\"\n"), "{:?}", e.source);
        assert!(insert(DECK, Some(1), true, "rect").is_err(), "use is not an element");
        assert!(insert("slide\n  rect\n", Some(2), true, "text \"a\"").unwrap_err().contains("holds nothing"));
        let e = insert("", None, false, "slide\n  text \"First\"").unwrap();
        assert_eq!(e.source, "slide\n  text \"First\"\n");
    }

    #[test]
    fn notes_are_read_and_written_as_paragraphs_under_the_slide() {
        let src = "slide padding 100\n  notes \"Open with the number.\"\n  text \"40\"\n  notes \"Then {n} reasons.\"\n  notes \"A \\\"quote\\\" and *stars*.\"\n";
        let n = notes_of(src, 1).unwrap();
        assert_eq!(n.text, "Open with the number.\n\nA \"quote\" and *stars*.");
        assert_eq!(n.fixed, [4], "made from a value: left to the code");
        let e = set_notes(src, 1, "First thing.\n\nSecond \"one\".\n\n").unwrap();
        assert_eq!(e.source, "slide padding 100\n  notes \"First thing.\"\n  notes \"Second \\\"one\\\".\"\n  text \"40\"\n  notes \"Then {n} reasons.\"\n");
        assert_eq!(notes_of(&e.source, 1).unwrap().text, "First thing.\n\nSecond \"one\".");
        let e = set_notes("slide\n  text \"a\"\n", 1, "Say it.").unwrap();
        assert_eq!(e.source, "slide\n  notes \"Say it.\"\n  text \"a\"\n");
        let e = set_notes("slide\n", 1, "Say it.").unwrap();
        assert_eq!(e.source, "slide\n  notes \"Say it.\"\n");
        assert_eq!(set_notes(&e.source, 1, "").unwrap().source, "slide\n");
        let written = set_notes("slide\n", 1, "Costs {x} and *a lot*.").unwrap();
        assert_eq!(notes_of(&written.source, 1).unwrap().text, "Costs {x} and *a lot*.", "braces and stars are words in notes");
    }
}
