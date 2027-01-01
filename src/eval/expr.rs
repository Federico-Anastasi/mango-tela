//! Expressions: values, operators and the built-in functions.

use super::*;

impl Eval<'_> {
    /// A value on an element line: a bare unknown name is a keyword.
    pub(super) fn arg(&self, e: &Expr, line: usize) -> R<Value> {
        if let Expr::Ident(name) = e
            && self.lookup(name).is_none()
            && !matches!(name.as_str(), "accent" | "slide_number" | "slide_count")
        {
            return Ok(Value::Word(name.clone()));
        }
        self.expr(e, line)
    }

    /// The words of a text: a string with its `{slide_number}` set between `NUMBER_MARK`s, so the number stays known as
    /// the slide's number for a writer that has a field for it.
    pub(super) fn text_value(&self, e: &Expr, line: usize) -> R<String> {
        let shown = |x: &Expr| -> R<String> {
            let s = self.expr(x, line)?.display();
            let is_number = matches!(x, Expr::Ident(n) if n == "slide_number") && self.lookup("slide_number").is_none();
            Ok(if is_number { format!("{NUMBER_MARK}{s}{NUMBER_MARK}") } else { s })
        };
        match e {
            Expr::Str(parts) => parts
                .iter()
                .map(|p| match p {
                    StrExpr::Lit(l) => Ok(l.clone()),
                    StrExpr::Expr(x) => shown(x),
                })
                .collect(),
            _ => shown(e),
        }
    }

    pub(super) fn expr(&self, e: &Expr, line: usize) -> R<Value> {
        let err = |m: String| Diagnostic::new(line, m);
        Ok(match e {
            Expr::Num(n) => Value::Num(*n),
            Expr::Color(c) => Value::Color(*c),
            Expr::Str(parts) => {
                let mut s = String::new();
                for p in parts {
                    match p {
                        StrExpr::Lit(l) => s.push_str(l),
                        StrExpr::Expr(x) => s.push_str(&self.expr(x, line)?.display()),
                    }
                }
                Value::Str(s)
            }
            Expr::Ident(name) => match name.as_str() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                "accent" if self.lookup(name).is_none() => Value::Color(self.accent),
                "slide_number" | "slide_count" if self.lookup(name).is_none() && self.slide_number == 0 => return Err(err(format!("`{name}` is known inside a slide"))),
                "slide_number" if self.lookup(name).is_none() => Value::Num(self.slide_number as f64),
                "slide_count" if self.lookup(name).is_none() => {
                    self.wants_count.set(true);
                    Value::Num(self.slide_count.unwrap_or(0) as f64)
                }
                // So a paint can be chosen away: `fill if(highlight, accent, none)`.
                "none" if self.lookup(name).is_none() => Value::Word(String::from("none")),
                _ => match self.lookup(name) {
                    Some(Value::Poison) => return Err(silent()),
                    Some(v) => v.clone(),
                    None => {
                        if self.scopes.get(1..self.frame()).is_some_and(|hidden| hidden.iter().any(|s| s.contains_key(name))) {
                            return Err(err(format!("`{name}` belongs to the lines that call this definition: a definition sees only its own values and the deck's variables, so give it as a value")));
                        }
                        let known: Vec<&str> = self.visible().flat_map(|s| s.keys().map(String::as_str)).collect();
                        return Err(err(format!("`{name}` is not defined{}", suggestion(name, &known))));
                    }
                },
            },
            Expr::List(items) => Value::List(items.iter().map(|i| self.expr(i, line)).collect::<R<_>>()?),
            Expr::Record(fields) => Value::Record(fields.iter().map(|(k, v)| Ok((k.clone(), self.expr(v, line)?))).collect::<R<_>>()?),
            Expr::Member(base, field) => member(self.expr(base, line)?, field, line)?,
            Expr::Index(base, idx) => {
                let b = self.expr(base, line)?;
                let i = self.expr(idx, line)?;
                match (b, i) {
                    (Value::List(items), Value::Num(n)) => {
                        let len = items.len() as i64;
                        let k = if n < 0.0 { len + n as i64 } else { n as i64 };
                        items.get(usize::try_from(k).unwrap_or(usize::MAX)).cloned().ok_or_else(|| err(format!("position {n} is outside the list ({len} items)")))?
                    }
                    (Value::Record(_), Value::Str(k)) => member(self.expr(base, line)?, &k, line)?,
                    (b, _) => return Err(err(format!("cannot index {}", b.type_name()))),
                }
            }
            Expr::Percent(inner) => Value::Pct(num(&self.expr(inner, line)?, line, "a percentage")?),
            Expr::Neg(inner) => match self.expr(inner, line)? {
                Value::Num(n) => Value::Num(-n),
                Value::Pct(n) => Value::Pct(-n),
                v => return Err(err(format!("cannot negate {}", v.type_name()))),
            },
            Expr::Not(inner) => Value::Bool(!truthy(&self.expr(inner, line)?)),
            Expr::Binary(op, a, b) => {
                let a = self.expr(a, line)?;
                if *op == "and" {
                    return Ok(Value::Bool(truthy(&a) && truthy(&self.expr(b, line)?)));
                }
                if *op == "or" {
                    return Ok(Value::Bool(truthy(&a) || truthy(&self.expr(b, line)?)));
                }
                binary(op, a, self.expr(b, line)?, line)?
            }
            // Only the branch taken is computed, so it may rely on the condition: `if(len(xs) > 0, xs[0], "")`.
            Expr::Call(name, args) if name == "if" && args.len() == 3 => {
                let branch = if truthy(&self.expr(&args[0], line)?) { &args[1] } else { &args[2] };
                self.expr(branch, line)?
            }
            Expr::Call(name, args) => {
                let vals = args.iter().map(|a| self.expr(a, line)).collect::<R<Vec<_>>>()?;
                self.builtin(name, vals, line)?
            }
        })
    }

    fn builtin(&self, name: &str, args: Vec<Value>, line: usize) -> R<Value> {
        let err = |m: String| Diagnostic::new(line, m);
        let nums = |args: &[Value]| -> R<Vec<f64>> {
            let flat: Vec<&Value> = match args {
                [Value::List(items)] => items.iter().collect(),
                _ => args.iter().collect(),
            };
            flat.into_iter().map(|v| num(v, line, "a number")).collect()
        };
        Ok(match name {
            "min" | "max" | "sum" | "avg" => {
                let n = nums(&args)?;
                if n.is_empty() {
                    return Err(err(format!("{name} of nothing")));
                }
                Value::Num(match name {
                    "min" => n.iter().copied().fold(f64::INFINITY, f64::min),
                    "max" => n.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    "sum" => n.iter().sum(),
                    _ => n.iter().sum::<f64>() / n.len() as f64,
                })
            }
            "len" => match args.as_slice() {
                [Value::List(i)] => Value::Num(i.len() as f64),
                [Value::Str(s)] => Value::Num(s.chars().count() as f64),
                _ => return Err(err("len takes a list or a text".into())),
            },
            // Degrees, clockwise from the top as in `arc` and `rotate`: x = sin, y = -cos.
            "sin" | "cos" => {
                let [v] = args.as_slice() else { return Err(err(format!("{name} takes one angle in degrees"))) };
                let a = num(v, line, "an angle")?.to_radians();
                Value::Num(if name == "sin" { a.sin() } else { a.cos() })
            }
            "mod" => {
                let [a, b] = args.as_slice() else { return Err(err(String::from("mod takes two numbers: mod(i, 2)"))) };
                let (a, b) = (num(a, line, "a number")?, num(b, line, "a number")?);
                if b == 0.0 {
                    return Err(err(String::from("mod by 0 has no value")));
                }
                Value::Num(a.rem_euclid(b))
            }
            "cumsum" => {
                let [Value::List(items)] = args.as_slice() else { return Err(err(String::from("cumsum takes a list of numbers"))) };
                let mut total = 0.0;
                Value::List(items.iter().map(|v| num(v, line, "cumsum").map(|n| {
                    total += n;
                    Value::Num(total)
                })).collect::<R<_>>()?)
            }
            "abs" | "floor" | "ceil" => {
                let [v] = args.as_slice() else { return Err(err(format!("{name} takes one number"))) };
                let n = num(v, line, "a number")?;
                Value::Num(match name {
                    "abs" => n.abs(),
                    "floor" => n.floor(),
                    _ => n.ceil(),
                })
            }
            "round" => {
                let n = num(args.first().ok_or_else(|| err("round takes a number".into()))?, line, "a number")?;
                let d = args.get(1).map(|v| num(v, line, "decimals")).transpose()?.unwrap_or(0.0);
                let f = 10f64.powi(d as i32);
                Value::Num((n * f).round() / f)
            }
            "fmt" => {
                let n = num(args.first().ok_or_else(|| err("fmt takes a number".into()))?, line, "a number")?;
                let d = args.get(1).map(|v| num(v, line, "decimals")).transpose()?.map(|x| x as usize);
                let mark = |i: usize| match args.get(i) {
                    None => Ok(None),
                    Some(Value::Str(s)) => Ok(Some(s.clone())),
                    Some(v) => Err(err(format!("the marks of fmt are texts in quotes, not {}", v.type_name()))),
                };
                let plain = format_number(n, d);
                Value::Str(match (mark(2)?, mark(3)?) {
                    (None, None) => plain,
                    (thousands, point) => {
                        let (sign, digits) = plain.strip_prefix('-').map_or(("", plain.as_str()), |d| ("-", d));
                        let (whole, part) = digits.split_once('.').map_or((digits, None), |(w, p)| (w, Some(p)));
                        let sep = thousands.unwrap_or_default();
                        let grouped: Vec<String> = whole.as_bytes().rchunks(3).rev().map(|c| String::from_utf8_lossy(c).into_owned()).collect();
                        let point = point.unwrap_or_else(|| String::from("."));
                        format!("{sign}{}{}", grouped.join(&sep), part.map(|p| format!("{point}{p}")).unwrap_or_default())
                    }
                })
            }
            "str" => Value::Str(args.iter().map(Value::display).collect::<Vec<_>>().join("")),
            "upper" | "lower" => {
                let [Value::Str(s)] = args.as_slice() else { return Err(err(format!("{name} takes a text"))) };
                Value::Str(if name == "upper" { s.to_uppercase() } else { s.to_lowercase() })
            }
            "join" => {
                let [Value::List(items), Value::Str(sep)] = args.as_slice() else { return Err(err("join takes a list and a separator: join(names, \", \")".into())) };
                Value::Str(items.iter().map(Value::display).collect::<Vec<_>>().join(sep))
            }
            "range" => {
                let n = nums(&args)?;
                let (a, b) = match n.as_slice() {
                    [b] => (0.0, *b),
                    [a, b] => (*a, *b),
                    _ => return Err(err("range takes an end, or a start and an end".into())),
                };
                if b - a > MAX_STEPS as f64 {
                    return Err(err("range too long".into()));
                }
                Value::List((a as i64..b as i64).map(|i| Value::Num(i as f64)).collect())
            }
            // With three values it is read before its values are computed.
            "if" => return Err(err("if takes three values: if(condition, then, else)".into())),
            "alpha" => {
                let [c, a] = args.as_slice() else { return Err(err("alpha takes a colour and an opacity from 0 to 1".into())) };
                let mut c = color(c, line)?;
                c[3] = (num(a, line, "an opacity")?.clamp(0.0, 1.0) * 255.0).round() as u8;
                Value::Color(c)
            }
            "mix" => {
                let [a, b, t] = args.as_slice() else { return Err(err("mix takes two colours and an amount from 0 to 1".into())) };
                let (a, b, t) = (color(a, line)?, color(b, line)?, num(t, line, "an amount")?.clamp(0.0, 1.0));
                let m = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round() as u8;
                Value::Color([m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]), m(a[3], b[3])])
            }
            "gradient" => {
                let (angle, colors) = match args.first() {
                    Some(Value::Num(a)) => (*a as f32, &args[1..]),
                    _ => (180.0, &args[..]),
                };
                let stops = colors.iter().map(|c| color(c, line)).collect::<R<Vec<_>>>()?;
                if stops.len() < 2 {
                    return Err(err("gradient takes at least two colours, and an angle first if you want: gradient(135, #111, #333)".into()));
                }
                Value::Paint(Paint::Linear { angle, stops })
            }
            "radial" => {
                let stops = args.iter().map(|c| color(c, line)).collect::<R<Vec<_>>>()?;
                if stops.len() < 2 {
                    return Err(err("radial takes at least two colours, from the centre outwards".into()));
                }
                Value::Paint(Paint::Radial { stops })
            }
            "series" => {
                let Some(Value::List(items)) = args.first() else {
                    return Err(err("series takes a list of numbers, and optionally the lowest and highest value: series(sales.revenue, 0, 2000)".into()));
                };
                let v = items.iter().map(|x| num(x, line, "a value")).collect::<R<Vec<_>>>()?;
                let lo = args.get(1).map(|x| num(x, line, "the lowest value")).transpose()?.unwrap_or_else(|| v.iter().copied().fold(f64::INFINITY, f64::min));
                let hi = args.get(2).map(|x| num(x, line, "the highest value")).transpose()?.unwrap_or_else(|| v.iter().copied().fold(f64::NEG_INFINITY, f64::max));
                let n = v.len();
                Value::List(
                    v.iter()
                        .enumerate()
                        .map(|(i, y)| {
                            let x = if n > 1 { i as f64 / (n - 1) as f64 } else { 0.5 };
                            let y = if hi > lo { 1.0 - (y - lo) / (hi - lo) } else { 0.5 };
                            Value::List(vec![Value::Num(x), Value::Num(y)])
                        })
                        .collect(),
                )
            }
            "zip" => {
                let [Value::List(a), Value::List(b)] = args.as_slice() else {
                    return Err(err("zip takes two lists and pairs them: zip(day.hour, day.sun)".into()));
                };
                Value::List(a.iter().zip(b).map(|(x, y)| Value::List(vec![x.clone(), y.clone()])).collect())
            }
            "csv" => {
                let [Value::Str(path)] = args.as_slice() else { return Err(err("csv takes a file name in quotes".into())) };
                let text = self.text_file(path, line)?;
                read_csv(&text).map_err(|m| err(format!("\"{path}\": {m}")))?
            }
            _ => {
                const FUNCS: &[&str] = &["min", "max", "sum", "avg", "len", "abs", "floor", "ceil", "round", "sin", "cos", "mod", "cumsum", "fmt", "str", "upper", "lower", "join", "range", "if", "alpha", "mix", "gradient", "radial", "series", "zip", "csv"];
                return Err(err(format!("`{name}` is not a function{}", suggestion(name, FUNCS))));
            }
        })
    }
}

pub(super) fn read_csv(text: &str) -> Result<Value, String> {
    let mut reader = csv::ReaderBuilder::new().trim(csv::Trim::All).from_reader(text.as_bytes());
    let headers: Vec<String> = reader.headers().map_err(|e| e.to_string())?.iter().map(str::to_string).collect();
    let mut rows = Vec::new();
    for rec in reader.records() {
        let rec = rec.map_err(|e| e.to_string())?;
        rows.push(Value::Record(
            headers
                .iter()
                .zip(rec.iter())
                .map(|(h, cell)| {
                    let v = match cell {
                        "true" => Value::Bool(true),
                        "false" => Value::Bool(false),
                        _ => decimal(cell).map_or_else(|| Value::Str(cell.to_string()), Value::Num),
                    };
                    (h.clone(), v)
                })
                .collect(),
        ));
    }
    Ok(Value::List(rows))
}

/// A number written out in decimals, `-3.5` or `120`: a code with leading zeros, `NaN` or `1e3` stays text.
fn decimal(cell: &str) -> Option<f64> {
    let body = cell.strip_prefix('-').unwrap_or(cell);
    let (whole, part) = body.split_once('.').map_or((body, None), |(w, p)| (w, Some(p)));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let written = digits(whole) && (whole == "0" || !whole.starts_with('0')) && part.is_none_or(digits);
    written.then(|| cell.parse().ok()).flatten()
}

fn member(base: Value, field: &str, line: usize) -> R<Value> {
    match base {
        Value::Record(fields) => {
            if let Some((_, v)) = fields.iter().find(|(k, _)| k == field) {
                return Ok(v.clone());
            }
            let known: Vec<&str> = fields.iter().map(|(k, _)| k.as_str()).collect();
            Err(Diagnostic::new(line, format!("no field `{field}`{}: the fields are {}", suggestion(field, &known), known.join(", "))))
        }
        Value::List(items) => Ok(Value::List(items.into_iter().map(|i| member(i, field, line)).collect::<R<_>>()?)),
        v => Err(Diagnostic::new(line, format!("{} has no field `{field}`", v.type_name()))),
    }
}

fn binary(op: &str, a: Value, b: Value, line: usize) -> R<Value> {
    use Value::*;
    let err = || Diagnostic::new(line, format!("cannot do `{op}` between {} and {}", a.type_name(), b.type_name()));
    Ok(match (op, &a, &b) {
        ("+", Str(x), y) => Str(format!("{x}{}", y.display())),
        ("+", x, Str(y)) => Str(format!("{}{y}", x.display())),
        ("+" | "-" | "*" | "/", Num(x), Num(y)) => {
            let n = match op {
                "+" => x + y,
                "-" => x - y,
                "*" => x * y,
                _ => {
                    if *y == 0.0 {
                        return Err(Diagnostic::new(line, "division by zero"));
                    }
                    x / y
                }
            };
            if !n.is_finite() {
                return Err(Diagnostic::new(line, format!("the result of `{op}` is too large to be a number")));
            }
            Num(n)
        }
        ("==", _, _) => Bool(a == b),
        ("!=", _, _) => Bool(a != b),
        ("<" | ">" | "<=" | ">=", Num(x), Num(y)) => Bool(cmp(op, x.partial_cmp(y))),
        ("<" | ">" | "<=" | ">=", Str(x), Str(y)) => Bool(cmp(op, Some(x.cmp(y)))),
        _ => return Err(err()),
    })
}

fn cmp(op: &str, o: Option<std::cmp::Ordering>) -> bool {
    use std::cmp::Ordering::*;
    matches!((op, o), ("<", Some(Less)) | (">", Some(Greater)) | ("<=", Some(Less | Equal)) | (">=", Some(Greater | Equal)))
}

pub(super) fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Num(n) => *n != 0.0,
        Value::Str(s) => !s.is_empty(),
        Value::List(l) => !l.is_empty(),
        _ => true,
    }
}
