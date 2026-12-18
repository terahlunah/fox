//! `lines paras words chars nums split scan grid`

use num_bigint::BigInt;

use super::{Builtin, Ctx, str_arg};
use crate::{
    diag::Diag,
    eval::{Flow, Interp, R},
    value::{Dict, VMap, Value},
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "lines",
        params: "s",
        arity: 1,
        lift: true,
        sig: r#"lines(s: str) → list[str]"#,
        doc: r#"Splits `s` into lines; a trailing newline adds no empty line."#,
        example: r#""a\nb\n".lines  # ["a", "b"]"#,
        f: lines,
    },
    Builtin {
        name: "paras",
        params: "s",
        arity: 1,
        lift: true,
        sig: r#"paras(s: str) → list[str]"#,
        doc: r#"Splits `s` into blank-line separated blocks; inner line breaks are kept."#,
        example: r#""a\nb\n\nc".paras  # ["a\nb", "c"]"#,
        f: paras,
    },
    Builtin {
        name: "words",
        params: "s",
        arity: 1,
        lift: true,
        sig: r#"words(s: str) → list[str]"#,
        doc: r#"Splits `s` on runs of whitespace."#,
        example: r#""a  b\tc".words  # ["a", "b", "c"]"#,
        f: words,
    },
    Builtin {
        name: "chars",
        params: "s",
        arity: 1,
        lift: true,
        sig: r#"chars(s: str) → list[str]"#,
        doc: r#"The characters of `s`, each a one-character str."#,
        example: r#""abc".chars  # ["a", "b", "c"]"#,
        f: chars,
    },
    Builtin {
        name: "nums",
        params: "s",
        arity: 1,
        lift: true,
        sig: r#"nums(s: str) → list[num]"#,
        doc: r#"All signed integers in `s`. A `-` is a sign unless it directly follows a letter or digit, so `"2-4"` gives `[2, 4]`."#,
        example: r#""x=-5, 2-4".nums  # [-5, 2, 4]"#,
        f: nums,
    },
    Builtin {
        name: "split",
        params: "s, sep",
        arity: 2,
        lift: true,
        sig: r#"split(s: str, sep: str | list[str]) → list[str]"#,
        doc: r#"Splits `s` at every occurrence of `sep`, or of any separator in a list of them (the longest wins where several match); empty pieces are kept, an empty separator is an error."#,
        example: r#""a,b,,c".split(",")  # ["a", "b", "", "c"]"#,
        f: split,
    },
    Builtin {
        name: "scan",
        params: "s, pattern",
        arity: 2,
        lift: true,
        sig: r#"scan(s: str, pattern: str | dict[str, fn]) → any"#,
        doc: r#"Matches all of `s` against `pattern`, where each `_` or `#` is a hole and the text between holes must match exactly. `_` captures anything, as a num if it is an integer literal (`-5`, `+5`, `007`) and a str otherwise; `#` captures only an integer literal, as a num. Returns the captures as a list, or `nil` if `s` does not match. A hole takes at least one character, as few as possible; a final hole takes the rest. `__` and `##` stand for a literal `_` and `#`. Two adjacent holes are an error. With a dict of patterns to functions, the patterns are tried in order and the first that matches calls its function with the captures as arguments: the result is its value, or `nil` if no pattern matches."#,
        example: r#""move 3 from 1 to 2".scan("move # from _ to _")  # [3, 1, 2]"#,
        f: scan,
    },
    Builtin {
        name: "grid",
        params: "s",
        arity: 1,
        lift: true,
        sig: r#"grid(s: str) → dict[[num, num], str]"#,
        doc: r#"A dict `[x, y]: char` of the lines of `s`; x is the column, y the row (down)."#,
        example: r#""ab\ncd".grid[[1, 0]]  # "b""#,
        f: grid,
    },
];

fn lines(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let s = str_arg(c, &a, 0)?;
    Ok(Value::list(s.lines().map(Value::str).collect()))
}

/// Blocks separated by one or more blank lines; inner line breaks are kept.
fn paras(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let s = str_arg(c, &a, 0)?;
    let mut out = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    for line in s.lines() {
        if line.trim().is_empty() {
            if !cur.is_empty() {
                out.push(Value::str(cur.join("\n")));
                cur.clear();
            }
        } else {
            cur.push(line);
        }
    }
    if !cur.is_empty() {
        out.push(Value::str(cur.join("\n")));
    }
    Ok(Value::list(out))
}

fn words(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let s = str_arg(c, &a, 0)?;
    Ok(Value::list(s.split_whitespace().map(Value::str).collect()))
}

fn chars(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let s = str_arg(c, &a, 0)?;
    Ok(Value::list(
        s.chars().map(|ch| Value::str(ch.to_string())).collect(),
    ))
}

/// All integers in the text. A `-` is a sign unless it directly follows a letter or digit, so
/// `"2-4"` is `[2, 4]` while `"x=-5"` is `[-5]`.
fn nums(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    Ok(Value::list(scan_ints(str_arg(c, &a, 0)?)))
}

/// Shared with `num`, which counts the integers to pick its hint.
pub fn scan_ints(s: &str) -> Vec<Value> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let neg = i > 0 && b[i - 1] == b'-' && !(i > 1 && b[i - 2].is_ascii_alphanumeric());
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        // Digit runs beyond i64 are big integers; negating after parsing keeps `-2^63` exact.
        let digits = &s[start..i];
        out.push(match digits.parse::<i64>() {
            Ok(n) => Value::Int(if neg { -n } else { n }),
            Err(_) => {
                let n: BigInt = digits.parse().expect("ascii digits");
                Value::big(if neg { -n } else { n })
            }
        });
    }
    out
}

fn split(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let s = str_arg(c, &a, 0)?;
    let bad = || c.arg_err(1, "a non-empty separator or a list of them", &a[1]);
    let seps: Vec<&str> = match &a[1] {
        Value::Str(sep) => vec![&**sep],
        Value::List(l) => l
            .iter()
            .map(|v| match v {
                Value::Str(sep) => Ok(&**sep),
                _ => Err(bad()),
            })
            .collect::<Result<_, _>>()?,
        _ => return Err(bad()),
    };
    if seps.is_empty() || seps.iter().any(|sep| sep.is_empty()) {
        return Err(bad());
    }
    let mut parts = Vec::new();
    let (mut start, mut i) = (0, 0);
    while i < s.len() {
        // Longest match wins so that `": "` takes precedence over `" "`.
        match seps
            .iter()
            .filter(|sep| s[i..].starts_with(**sep))
            .map(|sep| sep.len())
            .max()
        {
            Some(n) => {
                parts.push(Value::str(&s[start..i]));
                i += n;
                start = i;
            }
            None => i += s[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
    parts.push(Value::str(&s[start..]));
    Ok(Value::list(parts))
}

/// Matches the whole of `s` against `pattern`, or against each pattern of a dict in order and
/// calls the first match's handler; see the builtin's doc.
fn scan(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let s = str_arg(c, &a, 0)?;
    let Value::Dict(table) = &a[1] else {
        let caps = scan_one(c, s, str_arg(c, &a, 1)?)?;
        return Ok(caps.map_or(Value::Nil, Value::list));
    };
    for (pattern, handler) in &table.map {
        let (Value::Str(pattern), Value::Func(_)) = (pattern, handler) else {
            return Err(c.arg_err(1, "a pattern or a dict of patterns to functions", &a[1]));
        };
        if let Some(caps) = scan_one(c, s, pattern)? {
            return it.call_cb(handler, caps, c);
        }
    }
    Ok(Value::Nil)
}

/// The captures of `s` against one pattern, or `None` if it does not match.
fn scan_one(c: &Ctx, s: &str, pattern: &str) -> Result<Option<Vec<Value>>, Flow> {
    let (lits, holes) = scan_pattern(pattern);
    if lits.iter().skip(1).rev().skip(1).any(|l| l.is_empty()) {
        return Err(Diag::new("`scan` pattern has two adjacent holes", c.arg_span(1))
            .primary_text("two holes in a row cannot be split into two captures")
            .hint("separate the holes with literal text, or write `__` or `##` for a literal `_` or `#`")
            .into());
    }
    let Some(rest) = s.strip_prefix(lits[0].as_str()) else {
        return Ok(None);
    };
    let mut caps = Vec::new();
    Ok(scan_from(rest, &lits[1..], &holes, &mut caps)
        .then(|| caps.into_iter().map(capture).collect()))
}

/// Splits a pattern into its literals and holes: n holes give n + 1 literals. `true` marks a `#`
/// hole. `__` and `##` are literal characters.
fn scan_pattern(p: &str) -> (Vec<String>, Vec<bool>) {
    let (mut lits, mut holes) = (vec![String::new()], Vec::new());
    let mut it = p.chars().peekable();
    while let Some(ch) = it.next() {
        if (ch == '_' || ch == '#') && it.next_if_eq(&ch).is_none() {
            holes.push(ch == '#');
            lits.push(String::new());
        } else {
            lits.last_mut().expect("never empty").push(ch);
        }
    }
    (lits, holes)
}

/// Matches `lits` (each preceded by its hole in `holes`) against `s`, pushing one capture per
/// hole. A hole tries the shortest capture first and falls back to longer ones.
fn scan_from<'a>(s: &'a str, lits: &[String], holes: &[bool], caps: &mut Vec<&'a str>) -> bool {
    let (Some((lit, later)), Some((&int, holes))) = (lits.split_first(), holes.split_first())
    else {
        return s.is_empty();
    };
    // Capture ends: after one character, after two, ..., the whole of `s`.
    let ends = s.char_indices().skip(1).map(|(i, _)| i).chain([s.len()]);
    for end in ends.filter(|&e| e > 0) {
        if int && !is_int(&s[..end]) {
            continue;
        }
        if let Some(rest) = s[end..].strip_prefix(lit.as_str()) {
            caps.push(&s[..end]);
            if scan_from(rest, later, holes, caps) {
                return true;
            }
            caps.pop();
        }
    }
    false
}

/// Digits with an optional sign; `+` appears in AoC inputs as in `+3` offsets.
fn is_int(text: &str) -> bool {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// An integer literal as `num` reads it becomes a num, anything else stays a str.
fn capture(text: &str) -> Value {
    if !is_int(text) {
        return Value::str(text);
    }
    match text.parse::<i64>() {
        Ok(n) => Value::Int(n),
        Err(_) => Value::big(text.parse::<BigInt>().expect("digits")),
    }
}

/// `[[x, y]: char]`, x the column and y the row.
fn grid(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let s = str_arg(c, &a, 0)?;
    let mut map = VMap::default();
    for (y, line) in s.lines().enumerate() {
        for (x, ch) in line.chars().enumerate() {
            map.insert(
                Value::list(vec![Value::Int(x as i64), Value::Int(y as i64)]),
                Value::str(ch.to_string()),
            );
        }
    }
    Ok(Value::Dict(std::rc::Rc::new(Dict { map, default: None })))
}
