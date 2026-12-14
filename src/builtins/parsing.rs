//! `lines paras words chars nums split grid`

use indexmap::IndexMap;
use num_bigint::BigInt;

use super::{Builtin, Ctx, str_arg};
use crate::{
    eval::{Interp, R},
    value::{Dict, Value},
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

/// `[[x, y]: char]`, x the column and y the row.
fn grid(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let s = str_arg(c, &a, 0)?;
    let mut map = IndexMap::new();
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
