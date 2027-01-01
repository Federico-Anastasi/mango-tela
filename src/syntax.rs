//! Tela source to statements: lines are tokenized, nested by indentation, then parsed.

use crate::props::{element, prop, prop_names};
use crate::Diagnostic;

mod lex;

use lex::lex;

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Ident(String),
    Num(f64),
    Str(Vec<StrPart>),
    Color([u8; 4]),
    Sym(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub enum StrPart {
    Lit(String),
    Code(Toks),
}

/// The tokens of a line, and for each whether a space comes before it: `max(xs)` is a call, `max (xs)` two values.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Toks {
    pub toks: Vec<Tok>,
    pub spaced: Vec<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64),
    Str(Vec<StrExpr>),
    Color([u8; 4]),
    Ident(String),
    List(Vec<Expr>),
    Record(Vec<(String, Expr)>),
    Member(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    Percent(Box<Expr>),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum StrExpr {
    Lit(String),
    Expr(Expr),
}

/// A value on an element line. On the call of a definition, a bare name followed by a value may name that value;
/// whether it does depends on the definition's parameters, known only when the line is run.
#[derive(Debug, Clone, PartialEq)]
pub struct Arg {
    pub name: Option<String>,
    pub value: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Prop {
    pub key: String,
    pub values: Vec<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Deck { props: Vec<Prop>, line: usize },
    Let { name: String, value: Expr, line: usize },
    Table { name: String, columns: Vec<String>, rows: Vec<(Vec<Expr>, usize)>, line: usize },
    Def { name: String, params: Vec<(String, Option<Expr>)>, body: Vec<Stmt>, line: usize },
    For { var: String, index: Option<String>, iter: Expr, body: Vec<Stmt>, line: usize },
    If { cond: Expr, then: Vec<Stmt>, otherwise: Vec<Stmt>, line: usize },
    Elem { kind: String, args: Vec<Arg>, props: Vec<Prop>, children: Vec<Stmt>, line: usize },
    /// Inside a definition: where the lines written under a call go.
    Content { line: usize },
    /// Brings in the settings, variables and definitions of another file.
    Use { path: String, line: usize },
    /// A line left out for an error, by its first word: a slide that keeps its place. A definition or a variable left
    /// out keeps its name, so its uses are not reported again. On a top-level block that holds lines that did read,
    /// `rest` is those lines: they are run to find what else is wrong, and none of what they draw is kept.
    Broken { head: String, name: Option<String>, line: usize, rest: Vec<Stmt> },
}

/// A literal `*` written as `\*` survives emphasis parsing as this character.
pub const LITERAL_STAR: char = '\u{E000}';

struct RawLine<'a> {
    indent: usize,
    tokens: Result<Toks, Diagnostic>,
    no: usize,
    text: &'a str,
}

/// The statements, and the errors found reading them. A line that does not read is left out, and the lines after it
/// are still read, so every mistake is found in one pass. A top-level block with an error stays as `Stmt::Broken`, so a
/// slide keeps its place and is not drawn.
pub fn parse(source: &str) -> (Vec<Stmt>, Vec<Diagnostic>) {
    // Editors on Windows, PowerShell among them, start a UTF-8 file with a byte order mark.
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut blocks: Vec<Vec<RawLine>> = Vec::new();
    for (i, text) in source.lines().enumerate() {
        let no = i + 1;
        let indent = text.len() - text.trim_start_matches(' ').len();
        let tokens = if text[indent..].starts_with('\t') { Err(Diagnostic::new(no, "indent with spaces, not tabs")) } else { lex(&text[indent..], no) };
        if tokens.as_ref().is_ok_and(|t| t.toks.is_empty()) {
            continue;
        }
        let else_of_if = is_word(&tokens, "else") && blocks.last().is_some_and(|b| is_word(&b[0].tokens, "if"));
        if blocks.is_empty() || (indent == 0 && !else_of_if) {
            blocks.push(Vec::new());
        }
        blocks.last_mut().expect("a block").push(RawLine { indent, tokens, no, text: &text[indent..] });
    }
    let mut stmts = Vec::new();
    let mut diags = Vec::new();
    for block in blocks {
        let (line, (head, name)) = (block[0].no, head_of(block[0].text));
        let mut reader = Reader { lines: &block, pos: 0, diags: Vec::new() };
        let found = reader.block(0, 0);
        if reader.diags.is_empty() {
            stmts.extend(found);
            continue;
        }
        diags.append(&mut reader.diags);
        // When the first line itself is broken, that is what is left out; otherwise the lines that did read are kept
        // for the evaluator to look through, except for a definition, which is left out whole.
        if matches!(found.first(), Some(Stmt::Broken { line: l, .. }) if *l == line) {
            stmts.extend(found.into_iter().take(1));
        } else {
            let rest = if head == "def" { Vec::new() } else { found };
            stmts.push(Stmt::Broken { head, name, line, rest });
        }
    }
    (stmts, diags)
}

fn is_word(tokens: &Result<Toks, Diagnostic>, word: &str) -> bool {
    matches!(tokens, Ok(t) if matches!(t.toks.first(), Some(Tok::Ident(w)) if w == word))
}

/// The first word of a line, and for a definition or a variable the name it gives.
fn head_of(text: &str) -> (String, Option<String>) {
    let mut words = text.split(|c: char| c.is_whitespace() || c == '(' || c == '=');
    let head = words.next().unwrap_or("").to_string();
    let name = if head == "def" || head == "let" { words.find(|w| !w.is_empty()).filter(|w| w.starts_with(|c: char| c.is_alphabetic() || c == '_')).map(str::to_string) } else { None };
    (head, name)
}

struct Reader<'a> {
    lines: &'a [RawLine<'a>],
    pos: usize,
    diags: Vec<Diagnostic>,
}

impl<'a> Reader<'a> {
    /// The statements at `indent`, each with what is indented under it.
    fn block(&mut self, indent: usize, level: usize) -> Vec<Stmt> {
        let lines: &'a [RawLine<'a>] = self.lines;
        if level > MAX_NESTING {
            self.diags.push(too_deep(lines[self.pos].no));
            while lines.get(self.pos).is_some_and(|l| l.indent >= indent) {
                self.pos += 1;
            }
            return Vec::new();
        }
        let mut out = Vec::new();
        while let Some(line) = lines.get(self.pos) {
            if line.indent < indent {
                break;
            }
            if line.indent > indent {
                self.diags.push(Diagnostic::new(line.no, "unexpected indentation"));
                self.block(line.indent, level + 1);
                continue;
            }
            self.pos += 1;
            let child_indent = lines.get(self.pos).map(|l| l.indent).filter(|&i| i > indent);
            let read = match &line.tokens {
                Ok(toks) => self.line(line, toks, child_indent, level),
                Err(d) => Err(d.clone()),
            };
            match read {
                Ok(stmt) => out.push(stmt),
                Err(d) => {
                    self.diags.push(d);
                    out.push(self.left_out(line));
                }
            }
        }
        out
    }

    /// A line that did not read: it stands for itself, and the lines that hang on it are passed over, since what they
    /// mean depends on it and a mistake in them would only be a consequence.
    fn left_out(&mut self, line: &RawLine) -> Stmt {
        let lines = self.lines;
        let (head, name) = head_of(line.text);
        loop {
            self.pass_under(line.indent);
            let Some(next) = lines.get(self.pos) else { break };
            // A line that cannot start a statement goes on with the broken one, as the rows of a list written over
            // several lines do; so does the else of an if, which is no stray else.
            let goes_on = match &next.tokens {
                Ok(t) => !matches!(t.toks.first(), Some(Tok::Ident(_))) || (head == "if" && next.indent == line.indent && is_word(&next.tokens, "else")),
                Err(_) => false,
            };
            if !goes_on {
                break;
            }
            self.pos += 1;
        }
        Stmt::Broken { head, name, line: line.no, rest: Vec::new() }
    }

    fn pass_under(&mut self, indent: usize) {
        while self.lines.get(self.pos).is_some_and(|l| l.indent > indent) {
            self.pos += 1;
        }
    }

    fn children(&mut self, child_indent: Option<usize>, level: usize) -> Vec<Stmt> {
        match child_indent {
            Some(i) => self.block(i, level + 1),
            None => Vec::new(),
        }
    }

    fn line(&mut self, line: &RawLine, toks: &Toks, child_indent: Option<usize>, level: usize) -> Result<Stmt, Diagnostic> {
        let no = line.no;
        let lines = self.lines;
        let mut p = Parser { toks: &toks.toks, spaced: &toks.spaced, i: 0, line: no, prefixes: 0 };
        let Some(Tok::Ident(head)) = p.peek().cloned() else {
            return Err(Diagnostic::new(no, "a line starts with a name: an element, let, def, for, if or deck"));
        };
        p.i += 1;
        let no_children = |what: &str| -> Result<(), Diagnostic> {
            if child_indent.is_some() {
                return Err(Diagnostic::new(no, format!("{what} takes no indented lines")));
            }
            Ok(())
        };
        match head.as_str() {
            "let" => {
                let name = free(p.ident("a name after let")?, "a variable", no)?;
                p.expect("=")?;
                if matches!(p.peek(), Some(Tok::Ident(t)) if t == "table") && p.toks.len() == p.i + 1 {
                    return self.table(name, child_indent, no);
                }
                let value = p.expr()?;
                p.end()?;
                no_children("let")?;
                Ok(Stmt::Let { name, value, line: no })
            }
            "def" => {
                let name = free(p.ident("a name after def")?, "a definition", no)?;
                let mut params = Vec::new();
                // `def footer` is `def footer()`.
                if p.peek().is_some() {
                    p.expect("(")?;
                    while !p.eat(")") {
                        if !params.is_empty() {
                            p.expect(",")?;
                        }
                        let param = free(p.ident("a parameter name")?, "a value of a definition", no)?;
                        let default = if p.eat("=") { Some(p.expr()?) } else { None };
                        params.push((param, default));
                    }
                }
                p.end()?;
                let body = self.children(child_indent, level);
                Ok(Stmt::Def { name, params, body, line: no })
            }
            "for" => {
                let first = free(p.ident("a name after for")?, "a variable", no)?;
                let (var, index) = if p.eat(",") { (free(p.ident("a name after the comma")?, "a variable", no)?, Some(first)) } else { (first, None) };
                match p.next() {
                    Some(Tok::Ident(t)) if t == "in" => {}
                    _ => return Err(Diagnostic::new(no, "expected `in`, as in: for row in sales")),
                }
                let iter = p.expr()?;
                p.end()?;
                let body = self.children(child_indent, level);
                Ok(Stmt::For { var, index, iter, body, line: no })
            }
            "if" => {
                let cond = p.expr()?;
                p.end()?;
                let then = self.children(child_indent, level);
                let indent = line.indent;
                let mut otherwise = Vec::new();
                if lines.get(self.pos).is_some_and(|l| l.indent == indent && is_word(&l.tokens, "else")) {
                    let else_line = &lines[self.pos];
                    let Ok(else_toks) = &else_line.tokens else { unreachable!("an else line has tokens") };
                    let chained = matches!(else_toks.toks.get(1), Some(Tok::Ident(t)) if t == "if");
                    if else_toks.toks.len() != 1 && !chained {
                        return Err(Diagnostic::new(else_line.no, "else stands alone on its line, or starts an else if"));
                    }
                    self.pos += 1;
                    let ci = lines.get(self.pos).map(|l| l.indent).filter(|&i| i > indent);
                    otherwise = if chained {
                        // `else if …` is the `if …` the else holds, and it takes the else that follows it.
                        let rest = Toks { toks: else_toks.toks[1..].to_vec(), spaced: else_toks.spaced[1..].to_vec() };
                        let rest_line = RawLine { indent, no: else_line.no, tokens: Ok(rest.clone()), text: else_line.text.trim_start_matches("else").trim_start() };
                        if level >= MAX_NESTING {
                            return Err(too_deep(else_line.no));
                        }
                        vec![self.line(&rest_line, &rest, ci, level + 1)?]
                    } else {
                        self.children(ci, level)
                    };
                }
                Ok(Stmt::If { cond, then, otherwise, line: no })
            }
            "else" => Err(Diagnostic::new(no, "else without an if right above it")),
            "content" => {
                if p.peek().is_some() {
                    return Err(Diagnostic::new(no, "`content` takes no value: it stands alone where the lines written under a call go"));
                }
                no_children("content")?;
                Ok(Stmt::Content { line: no })
            }
            "use" => {
                let path = match p.next() {
                    Some(Tok::Str(parts)) => match parts.as_slice() {
                        [StrPart::Lit(path)] => path.clone(),
                        _ => return Err(Diagnostic::new(no, "use takes a plain file name in quotes, without {…}")),
                    },
                    _ => return Err(Diagnostic::new(no, "use takes a file name in quotes: use \"brand.tela\"")),
                };
                p.end()?;
                no_children("use")?;
                Ok(Stmt::Use { path, line: no })
            }
            "deck" => {
                let props = p.props("deck", None, 0)?;
                no_children("deck")?;
                Ok(Stmt::Deck { props, line: no })
            }
            _ => {
                // Built-in elements take a known number of values, so a misspelt property is caught here.
                let builtin = element(&head).is_some();
                // `footer()` is `footer`.
                if !builtin && matches!(p.peek(), Some(Tok::Sym("("))) && p.touching() && matches!(p.toks.get(p.i + 1), Some(Tok::Sym(")"))) {
                    p.i += 2;
                }
                if !builtin && matches!(p.peek(), Some(Tok::Sym("("))) && p.touching() {
                    // `name(a, b)` has a function call's shape: say it again as this language writes a call. A piece is its
                    // text and what stands at the top of it, outside quotes and brackets, where an operator or a space
                    // makes it an expression that needs parentheses.
                    let mut pieces = vec![(String::new(), String::new())];
                    let (mut depth, mut quoted) = (0usize, false);
                    let mut chars = line.text[line.text.find('(').map_or(line.text.len(), |at| at + 1)..].chars();
                    while let Some(c) = chars.next() {
                        let (value, top) = pieces.last_mut().expect("a piece is open");
                        if quoted {
                            value.push(c);
                            match c {
                                '\\' => value.extend(chars.next()),
                                '"' => quoted = false,
                                _ => {}
                            }
                            continue;
                        }
                        match c {
                            ')' if depth == 0 => break,
                            ',' if depth == 0 => {
                                pieces.push((String::new(), String::new()));
                                continue;
                            }
                            '"' => {
                                quoted = true;
                                value.push(c);
                                continue;
                            }
                            '(' | '[' | '{' => depth += 1,
                            ')' | ']' | '}' => depth = depth.saturating_sub(1),
                            _ => {}
                        }
                        value.push(c);
                        if depth == 0 {
                            top.push(c);
                        }
                    }
                    // One value in parentheses, `name(x)`, is a call with the value `(x)`; only a comma makes it wrong.
                    if pieces.len() > 1 {
                        let values: Vec<String> = pieces
                            .iter()
                            .map(|(v, top)| if top.trim().contains([' ', '+', '-', '*', '/', '%', '<', '>', '=', '!']) { format!("({})", v.trim()) } else { v.trim().to_string() })
                            .collect();
                        return Err(Diagnostic::new(no, format!("`{head}(…)` is not how a definition is called: write its values after the name, separated by spaces: `{head} {}`", values.join(" "))));
                    }
                }
                let max_args = element(&head).map_or(usize::MAX, |e| e.args);
                let mut args = Vec::new();
                while let Some(t) = p.peek() {
                    if args.len() == max_args || matches!(t, Tok::Ident(k) if prop(k).is_some()) && !p.call_follows() {
                        break;
                    }
                    let name = match t {
                        Tok::Ident(n) if !builtin && p.value_after_name() => Some(n.clone()),
                        _ => None,
                    };
                    if name.is_some() {
                        p.i += 1;
                    }
                    args.push(Arg { name, value: p.atom()? });
                }
                let room = element(&head).map_or(0, |e| e.args - args.len());
                let props = p.props(&head, (!builtin).then_some(&mut args), room)?;
                let children = self.children(child_indent, level);
                Ok(Stmt::Elem { kind: head, args, props, children, line: no })
            }
        }
    }

    /// `let name = table` and its lines: the column names, then a row each. Every row that does not read is reported,
    /// and the table is then left out whole.
    fn table(&mut self, name: String, child_indent: Option<usize>, no: usize) -> Result<Stmt, Diagnostic> {
        let Some(indent) = child_indent else {
            return Err(Diagnostic::new(no, "a table needs indented lines: the column names, then one line per row"));
        };
        let lines = self.lines;
        let mut rows = Vec::new();
        while let Some(line) = lines.get(self.pos).filter(|l| l.indent >= indent) {
            self.pos += 1;
            rows.push(match &line.tokens {
                _ if line.indent != indent => Err(Diagnostic::new(line.no, "table rows stay at the same indentation")),
                Err(d) => Err(d.clone()),
                Ok(toks) => {
                    let mut p = Parser { toks: &toks.toks, spaced: &toks.spaced, i: 0, line: line.no, prefixes: 0 };
                    let mut row = Vec::new();
                    let mut read = Ok(());
                    while p.peek().is_some() && read.is_ok() {
                        match p.atom() {
                            Ok(e) => row.push(e),
                            Err(d) => read = Err(d),
                        }
                    }
                    read.map(|()| (row, line.no))
                }
            });
        }
        let mut errs = Vec::new();
        let mut rows = rows.into_iter();
        match rows.next() {
            Some(Ok((header, header_no))) => {
                let columns: Vec<String> = header
                    .iter()
                    .filter_map(|e| match e {
                        Expr::Ident(n) => Some(n.clone()),
                        _ => None,
                    })
                    .collect();
                let header_ok = columns.len() == header.len();
                if !header_ok {
                    let word = header
                        .iter()
                        .find_map(|e| match e {
                            Expr::Str(parts) => match parts.as_slice() {
                                [StrExpr::Lit(text)] => Some(text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("_").to_lowercase()),
                                _ => None,
                            },
                            _ => None,
                        })
                        .filter(|w| !w.is_empty() && !w.starts_with(|c: char| c.is_ascii_digit()))
                        .unwrap_or_else(|| String::from("mwh_saved"));
                    errs.push(Diagnostic::new(header_no, format!("the first line of a table names its columns: one word each, as `{word}`, without quotes or brackets")));
                }
                let mut body = Vec::new();
                // One wrong header makes every row wrong: the first row says so.
                let mut counted = false;
                for row in rows {
                    match row {
                        Ok((row, row_no)) if header_ok && !counted && row.len() != columns.len() => {
                            counted = true;
                            let split = if row.len() < columns.len() { "; a column name is one word, so join the words of a name with `_`, as `mwh_saved`" } else { "" };
                            errs.push(Diagnostic::new(
                                row_no,
                                format!("this row has {} values, the table has {} columns: the header on line {header_no} reads as {}{split}", row.len(), columns.len(), columns.join(", ")),
                            ));
                        }
                        Ok(row) => body.push(row),
                        Err(d) => errs.push(d),
                    }
                }
                if errs.is_empty() {
                    return Ok(Stmt::Table { name, columns, rows: body, line: no });
                }
            }
            // The header is gone: the rows cannot be checked against it, only read.
            Some(Err(d)) => errs.extend(std::iter::once(d).chain(rows.filter_map(Result::err))),
            None => errs.push(Diagnostic::new(no, "a table needs a header line")),
        }
        let first = errs.remove(0);
        self.diags.extend(errs);
        Err(first)
    }
}

struct Parser<'a> {
    toks: &'a [Tok],
    spaced: &'a [bool],
    i: usize,
    line: usize,
    /// `-` and `not` in a row, each read by one more call.
    prefixes: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.i)
    }

    /// The next token touches the one before it, with no space between.
    fn touching(&self) -> bool {
        !self.spaced.get(self.i).copied().unwrap_or(true)
    }

    /// The name at the current token is a function: its parenthesis touches it, as in `upper(name)`.
    fn call_follows(&self) -> bool {
        matches!(self.toks.get(self.i + 1), Some(Tok::Sym("("))) && !self.spaced.get(self.i + 1).copied().unwrap_or(true)
    }

    /// After the name at the current token, a separate value follows.
    fn value_after_name(&self) -> bool {
        let starts_value = match self.toks.get(self.i + 1) {
            Some(Tok::Str(_) | Tok::Num(_) | Tok::Color(_)) => true,
            Some(Tok::Ident(k)) => prop(k).is_none(),
            Some(Tok::Sym(s)) => matches!(*s, "(" | "[" | "{" | "-"),
            None => false,
        };
        starts_value && self.spaced.get(self.i + 1).copied().unwrap_or(true)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.i).cloned();
        self.i += 1;
        t
    }

    fn err(&self, msg: impl Into<String>) -> Diagnostic {
        Diagnostic::new(self.line, msg)
    }

    fn eat(&mut self, sym: &str) -> bool {
        if matches!(self.peek(), Some(Tok::Sym(s)) if *s == sym) {
            self.i += 1;
            return true;
        }
        false
    }

    fn expect(&mut self, sym: &str) -> Result<(), Diagnostic> {
        if self.eat(sym) {
            return Ok(());
        }
        Err(self.err(format!("expected `{sym}`")))
    }

    fn ident(&mut self, what: &str) -> Result<String, Diagnostic> {
        match self.next() {
            Some(Tok::Ident(n)) => Ok(n),
            _ => Err(self.err(format!("expected {what}"))),
        }
    }

    fn end(&self) -> Result<(), Diagnostic> {
        if let Some(tok) = self.toks.get(self.i) {
            return Err(self.err(format!("unexpected `{}` at the end of the line", shown(tok))));
        }
        Ok(())
    }

    /// The properties of an element line; on the call of a definition (`named` given), a name that is not a property
    /// and has a value after it is one of the definition's values, given by name. `room`: the values the element still
    /// lacks, so that a value after its properties is told apart from one too many.
    fn props(&mut self, kind: &str, mut named: Option<&mut Vec<Arg>>, room: usize) -> Result<Vec<Prop>, Diagnostic> {
        let mut props: Vec<Prop> = Vec::new();
        while let Some(t) = self.next() {
            let key = match t {
                Tok::Ident(key) => key,
                other => {
                    let extra = shown(&other);
                    let full = props.last().and_then(|last| prop(&last.key).filter(|d| last.values.len() == d.max).map(|d| (last.key.as_str(), d.max)));
                    let fixed = element(kind).map(|e| e.args).or((kind == "deck").then_some(0));
                    // An operator after a whole value is an expression written without its parentheses.
                    let operator = matches!(&other, Tok::Sym(s) if ["+", "-", "*", "/"].contains(s));
                    let grouped = |name: &str, n: usize| {
                        let joined = if name == "text" && extra == "+" { ", or a text joins values with `{…}`, `text \"{a} {b}\"`" } else { "" };
                        format!("`{name}` takes {n} value{}: a value with `{extra}` goes in parentheses, `{name} (a {extra} b)`{joined}", if n == 1 { "" } else { "s" })
                    };
                    return Err(self.err(match (full, fixed) {
                        _ if room > 0 && !props.is_empty() => format!("a value follows the properties of {kind}: values go right after `{kind}`, before its properties"),
                        (Some((key, max)), Some(_)) if operator => grouped(key, max),
                        (Some((key, max)), Some(_)) => format!("`{key}` takes {max} value{}: `{extra}` is one too many", if max == 1 { "" } else { "s" }),
                        (None, Some(0)) if element(kind).is_some_and(|e| e.holds) => format!("`{kind}` takes no value, only properties: a text goes on a `text` line under it"),
                        (None, Some(0)) => format!("`{kind}` takes no value, only properties"),
                        (None, Some(n)) if props.is_empty() && operator => grouped(kind, n),
                        (None, Some(n)) if props.is_empty() => format!("`{kind}` takes {n} value{}: `{extra}` is one too many", if n == 1 { "" } else { "s" }),
                        _ => format!("a value follows the properties of {kind}: values go right after `{kind}`, before its properties"),
                    }));
                }
            };
            let Some(def) = prop(&key) else {
                let value_next = self.peek().is_some() && !matches!(self.peek(), Some(Tok::Ident(k)) if prop(k).is_some());
                if let (Some(args), true) = (named.as_deref_mut(), value_next) {
                    args.push(Arg { name: Some(key), value: self.atom()? });
                    continue;
                }
                return Err(self.err(format!("`{key}` is not a property{}", suggestion(&key, &prop_names()))));
            };
            let (min, max) = (def.min, def.max);
            let mut values = Vec::new();
            while values.len() < max {
                match self.peek() {
                    None => break,
                    // A property's own values come first: a name it still needs is its value, as in `fill accent`.
                    Some(Tok::Ident(k)) if prop(k).is_some() && !self.call_follows() && values.len() >= min => break,
                    Some(Tok::Sym("=")) => {
                        let example = self.toks.get(self.i + 1).map_or_else(|| "…".to_string(), shown);
                        return Err(self.err(format!("a property takes its values after a space, without `=`: `{key} {example}`")));
                    }
                    // `-` is left out: `at 10 -20` is two values.
                    Some(Tok::Sym(s)) if !values.is_empty() && ["+", "*", "/"].contains(s) => {
                        return Err(self.err(format!("a value with `{s}` goes in parentheses: `{key} (a {s} b)`")));
                    }
                    _ => values.push(self.atom()?),
                }
            }
            if values.len() < min {
                return Err(self.err(format!("`{key}` needs {min} value{}", if min == 1 { "" } else { "s" })));
            }
            props.push(Prop { key, values });
        }
        Ok(props)
    }

    /// A value on an element line: no infix operators, so that `at 10 -20` stays two values.
    fn atom(&mut self) -> Result<Expr, Diagnostic> {
        if self.eat("-") {
            return Ok(Expr::Neg(Box::new(self.postfix()?)));
        }
        self.postfix()
    }

    fn expr(&mut self) -> Result<Expr, Diagnostic> {
        self.or()
    }

    fn or(&mut self) -> Result<Expr, Diagnostic> {
        let mut left = self.and()?;
        while matches!(self.peek(), Some(Tok::Ident(t)) if t == "or") {
            self.i += 1;
            left = Expr::Binary("or", Box::new(left), Box::new(self.and()?));
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, Diagnostic> {
        let mut left = self.not()?;
        while matches!(self.peek(), Some(Tok::Ident(t)) if t == "and") {
            self.i += 1;
            left = Expr::Binary("and", Box::new(left), Box::new(self.not()?));
        }
        Ok(left)
    }

    fn not(&mut self) -> Result<Expr, Diagnostic> {
        if matches!(self.peek(), Some(Tok::Ident(t)) if t == "not") {
            self.i += 1;
            self.prefix()?;
            return Ok(Expr::Not(Box::new(self.not()?)));
        }
        self.cmp()
    }

    fn cmp(&mut self) -> Result<Expr, Diagnostic> {
        let left = self.add()?;
        for op in ["==", "!=", "<=", ">=", "<", ">"] {
            if self.eat(op) {
                return Ok(Expr::Binary(op, Box::new(left), Box::new(self.add()?)));
            }
        }
        Ok(left)
    }

    fn add(&mut self) -> Result<Expr, Diagnostic> {
        let mut left = self.mul()?;
        loop {
            let op = if self.eat("+") {
                "+"
            } else if self.eat("-") {
                "-"
            } else {
                return Ok(left);
            };
            left = Expr::Binary(op, Box::new(left), Box::new(self.mul()?));
        }
    }

    fn mul(&mut self) -> Result<Expr, Diagnostic> {
        let mut left = self.unary()?;
        loop {
            let op = if self.eat("*") {
                "*"
            } else if self.eat("/") {
                "/"
            } else {
                return Ok(left);
            };
            left = Expr::Binary(op, Box::new(left), Box::new(self.unary()?));
        }
    }

    fn unary(&mut self) -> Result<Expr, Diagnostic> {
        if self.eat("-") {
            self.prefix()?;
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        self.postfix()
    }

    fn prefix(&mut self) -> Result<(), Diagnostic> {
        self.prefixes += 1;
        if self.prefixes > MAX_NESTING {
            return Err(too_deep(self.line));
        }
        Ok(())
    }

    fn postfix(&mut self) -> Result<Expr, Diagnostic> {
        let mut e = self.primary()?;
        loop {
            if self.eat(".") {
                e = Expr::Member(Box::new(e), self.ident("a field name after the dot")?);
            } else if self.touching() && self.eat("[") {
                let idx = self.expr()?;
                self.expect("]")?;
                e = Expr::Index(Box::new(e), Box::new(idx));
            } else if self.eat("%") {
                e = Expr::Percent(Box::new(e));
            } else {
                return Ok(e);
            }
        }
    }

    fn primary(&mut self) -> Result<Expr, Diagnostic> {
        match self.next() {
            Some(Tok::Num(n)) => Ok(Expr::Num(n)),
            Some(Tok::Color(c)) => Ok(Expr::Color(c)),
            Some(Tok::Str(parts)) => {
                let mut out = Vec::new();
                for part in parts {
                    match part {
                        StrPart::Lit(s) => out.push(StrExpr::Lit(s)),
                        StrPart::Code(code) => {
                            let mut sub = Parser { toks: &code.toks, spaced: &code.spaced, i: 0, line: self.line, prefixes: 0 };
                            let e = sub.expr()?;
                            match sub.peek() {
                                None => {}
                                Some(Tok::Sym(":")) => return Err(sub.err("a `{…}` in a text holds one value, without a format after `:`: to format a number write {fmt(x, 0, \",\")}")),
                                Some(tok) => return Err(sub.err(format!("a `{{…}}` in a text holds one value: `{}` is left over", shown(tok)))),
                            }
                            out.push(StrExpr::Expr(e));
                        }
                    }
                }
                Ok(Expr::Str(out))
            }
            Some(Tok::Ident(name)) => {
                if self.touching() && self.eat("(") {
                    let mut args = Vec::new();
                    if !self.eat(")") {
                        loop {
                            args.push(self.expr()?);
                            if self.eat(")") {
                                break;
                            }
                            self.expect(",")?;
                        }
                    }
                    return Ok(Expr::Call(name, args));
                }
                Ok(Expr::Ident(name))
            }
            Some(Tok::Sym("(")) => {
                let e = self.expr()?;
                self.expect(")")?;
                Ok(e)
            }
            Some(Tok::Sym("[")) => {
                let mut items = Vec::new();
                if !self.eat("]") {
                    loop {
                        items.push(self.expr()?);
                        if self.eat("]") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                Ok(Expr::List(items))
            }
            Some(Tok::Sym("{")) => {
                let mut fields = Vec::new();
                if !self.eat("}") {
                    loop {
                        let k = self.ident("a field name")?;
                        self.expect(":")?;
                        fields.push((k, self.expr()?));
                        if self.eat("}") {
                            break;
                        }
                        self.expect(",")?;
                    }
                }
                Ok(Expr::Record(fields))
            }
            Some(Tok::Sym(s)) => Err(self.err(format!("unexpected `{s}`"))),
            None => Err(self.err("expected a value")),
        }
    }
}

/// Brackets, parentheses and texts inside one another, and lines indented under one another, at most: deeper input is
/// refused instead of exhausting the stack of the compiler that reads it.
const MAX_NESTING: usize = 64;

/// A name the deck gives (a variable, a definition, a value) cannot be one the language already uses on element lines.
fn free(name: String, what: &str, no: usize) -> Result<String, Diagnostic> {
    let taken = if prop(&name).is_some() { "a property" } else if element(&name).is_some() { "an element" } else { return Ok(name) };
    let other = instead(&name);
    Err(Diagnostic::new(no, format!("`{name}` is {taken}, so {what} cannot be called that: call it `{other}`, here and wherever it is used")))
}

/// A name the language leaves free, close in meaning to one it has taken.
fn instead(name: &str) -> String {
    const NEAR: &[(&str, &str)] = &[
        ("color", "tone"), ("fill", "paint"), ("accent", "highlight"), ("stroke", "edge"), ("size", "big"), ("weight", "heft"),
        ("w", "width"), ("h", "height"), ("text", "label"), ("page", "sheet"), ("line", "rule"), ("notes", "remarks"),
        ("row", "band"), ("column", "pillar"), ("list", "items"), ("image", "picture"), ("rect", "box"), ("at", "spot"),
        ("from", "start"), ("to", "end"), ("gap", "spacing"), ("font", "typeface"), ("radius", "rounding"), ("place", "where"),
        ("align", "side"), ("scale", "zoom"), ("shadow", "glow"), ("grid", "tiles"),
    ];
    let free = |n: &str| prop(n).is_none() && element(n).is_none();
    NEAR.iter().find(|(t, _)| *t == name).map(|(_, n)| n.to_string()).filter(|n| free(n)).unwrap_or_else(|| format!("my_{name}"))
}

/// A token as it is written in the source.
fn shown(tok: &Tok) -> String {
    match tok {
        Tok::Ident(n) => n.clone(),
        Tok::Num(n) => n.to_string(),
        Tok::Str(parts) => {
            let words: String = parts.iter().map(|p| if let StrPart::Lit(w) = p { w.as_str() } else { "{…}" }).collect();
            format!("\"{words}\"")
        }
        Tok::Color([r, g, b, 255]) => format!("#{r:02X}{g:02X}{b:02X}"),
        Tok::Color([r, g, b, a]) => format!("#{r:02X}{g:02X}{b:02X}{a:02X}"),
        Tok::Sym(s) => s.to_string(),
    }
}

fn too_deep(no: usize) -> Diagnostic {
    Diagnostic::new(no, format!("nested too deep: at most {MAX_NESTING} brackets, parentheses, texts or indented lines inside one another"))
}

/// `words` in quotes, read back as exactly these characters: no emphasis, no values in braces.
pub fn quote(words: &str) -> String {
    let mut out = String::from('"');
    for c in words.chars() {
        match c {
            '\\' | '"' | '{' | '}' | '*' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            '\u{a0}' => out.push_str("\\ "),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// « (did you mean `x`?)» when a known name is close enough.
pub fn suggestion(word: &str, known: &[&str]) -> String {
    known
        .iter()
        .map(|k| (distance(word, k), *k))
        // Close enough to be a slip: `colour` for `color`, not `arrow` for `row`.
        .filter(|(d, k)| *d <= (word.chars().count() / 3).max(1) && *d < k.len())
        .min()
        .map(|(_, k)| format!(" (did you mean `{k}`?)"))
        .unwrap_or_default()
}

/// Edits from one word to the other, two letters swapped counting as one.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    (0..=a.len()).for_each(|i| d[i][0] = i);
    (0..=b.len()).for_each(|j| d[0][j] = j);
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            d[i][j] = (d[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1])).min(d[i - 1][j] + 1).min(d[i][j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

#[cfg(test)]
mod tests;
