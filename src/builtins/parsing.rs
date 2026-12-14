//! `lines paras words chars ints split grid`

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
        f: lines,
    },
    Builtin {
        name: "paras",
        params: "s",
        arity: 1,
        f: paras,
    },
    Builtin {
        name: "words",
        params: "s",
        arity: 1,
        f: words,
    },
    Builtin {
        name: "chars",
        params: "s",
        arity: 1,
        f: chars,
    },
    Builtin {
        name: "ints",
        params: "s",
        arity: 1,
        f: ints,
    },
    Builtin {
        name: "split",
        params: "s, sep",
        arity: 2,
        f: split,
    },
    Builtin {
        name: "grid",
        params: "s",
        arity: 1,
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
fn ints(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let s = str_arg(c, &a, 0)?;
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
    Ok(Value::list(out))
}

fn split(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let s = str_arg(c, &a, 0)?;
    let sep = str_arg(c, &a, 1)?;
    if sep.is_empty() {
        return Err(c.arg_err(1, "a non-empty separator", &a[1]));
    }
    Ok(Value::list(s.split(&**sep).map(Value::str).collect()))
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
