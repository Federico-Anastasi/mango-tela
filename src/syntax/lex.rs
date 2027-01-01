//! Characters of a line to tokens.

use super::*;

const SYMS: &[&str] = &["==", "!=", "<=", ">=", "<", ">", "=", "(", ")", "[", "]", "{", "}", ",", ":", ".", "+", "-", "*", "/", "%"];

pub(super) fn lex(text: &str, no: usize) -> Result<Toks, Diagnostic> {
    lex_nested(text, no, 0)
}

/// `outer` is how many brackets and texts this text is already inside.
fn lex_nested(text: &str, no: usize, outer: usize) -> Result<Toks, Diagnostic> {
    let mut open = outer;
    let chars: Vec<char> = text.chars().collect();
    let mut toks = Vec::new();
    let mut spaced = Vec::new();
    let mut gap = true;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == ' ' {
            gap = true;
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            break;
        }
        // Every branch below makes exactly one token.
        spaced.push(gap);
        gap = false;
        if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let s: String = chars[start..i].iter().collect();
            let n = s.parse::<f64>().map_err(|_| Diagnostic::new(no, format!("`{s}` is not a number")))?;
            if !n.is_finite() {
                return Err(Diagnostic::new(no, "this number is too large"));
            }
            toks.push(Tok::Num(n));
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            toks.push(Tok::Ident(chars[start..i].iter().collect()));
            continue;
        }
        if c == '#' {
            let start = i + 1;
            i += 1;
            while i < chars.len() && chars[i].is_ascii_hexdigit() {
                i += 1;
            }
            let hex: String = chars[start..i].iter().collect();
            toks.push(Tok::Color(parse_hex(&hex).ok_or_else(|| Diagnostic::new(no, format!("`#{hex}` is not a color: write #RGB, #RRGGBB or #RRGGBBAA")))?));
            continue;
        }
        if c == '"' {
            i += 1;
            let mut parts = Vec::new();
            let mut lit = String::new();
            loop {
                let Some(&ch) = chars.get(i) else {
                    return Err(Diagnostic::new(no, "the text in quotes is not closed"));
                };
                i += 1;
                match ch {
                    '"' => break,
                    '\\' => {
                        let esc = chars.get(i).copied().ok_or_else(|| Diagnostic::new(no, "a backslash at the end of the text"))?;
                        i += 1;
                        lit.push(match esc {
                            'n' => '\n',
                            // A space that does not break: `2\ km` stays on one line.
                            ' ' => '\u{a0}',
                            '*' => LITERAL_STAR,
                            '"' | '\\' | '{' | '}' => esc,
                            _ => return Err(Diagnostic::new(no, format!("unknown escape `\\{esc}`"))),
                        });
                    }
                    '{' => {
                        let start = i;
                        let mut depth = 1;
                        while i < chars.len() && depth > 0 {
                            match chars[i] {
                                '{' => depth += 1,
                                '}' => depth -= 1,
                                _ => {}
                            }
                            i += 1;
                        }
                        if depth > 0 {
                            return Err(Diagnostic::new(no, "a `{` in the text is not closed"));
                        }
                        let code: String = chars[start..i - 1].iter().collect();
                        if !lit.is_empty() {
                            parts.push(StrPart::Lit(std::mem::take(&mut lit)));
                        }
                        if open + 1 > MAX_NESTING {
                            return Err(too_deep(no));
                        }
                        parts.push(StrPart::Code(lex_nested(&code, no, open + 1)?));
                    }
                    _ => lit.push(ch),
                }
            }
            if !lit.is_empty() || parts.is_empty() {
                parts.push(StrPart::Lit(lit));
            }
            toks.push(Tok::Str(parts));
            continue;
        }
        let rest: String = chars[i..chars.len().min(i + 2)].iter().collect();
        let Some(sym) = SYMS.iter().find(|s| rest.starts_with(**s)) else {
            return Err(Diagnostic::new(no, format!("unexpected character `{c}`")));
        };
        match *sym {
            "(" | "[" => open += 1,
            ")" | "]" => open = open.saturating_sub(1),
            _ => {}
        }
        if open > MAX_NESTING {
            return Err(too_deep(no));
        }
        toks.push(Tok::Sym(sym));
        i += sym.len();
    }
    Ok(Toks { toks, spaced })
}

fn parse_hex(hex: &str) -> Option<[u8; 4]> {
    let v = |s: &str| u8::from_str_radix(s, 16).ok();
    match hex.len() {
        3 => {
            let d: Vec<u8> = hex.chars().map(|c| c.to_digit(16).map(|n| n as u8 * 17)).collect::<Option<_>>()?;
            Some([d[0], d[1], d[2], 255])
        }
        6 => Some([v(&hex[0..2])?, v(&hex[2..4])?, v(&hex[4..6])?, 255]),
        8 => Some([v(&hex[0..2])?, v(&hex[2..4])?, v(&hex[4..6])?, v(&hex[6..8])?]),
        _ => None,
    }
}
