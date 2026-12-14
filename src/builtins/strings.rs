//! `trim join replace starts ends upper lower ord chr`

use super::{Builtin, Ctx, finite_arg, int_arg, str_arg};
use crate::{
    eval::{Interp, R},
    value::Value,
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "trim",
        params: "s",
        arity: 1,
        f: trim,
    },
    Builtin {
        name: "join",
        params: "xs, sep",
        arity: 2,
        f: join,
    },
    Builtin {
        name: "replace",
        params: "s, a, b",
        arity: 3,
        f: replace,
    },
    Builtin {
        name: "starts",
        params: "s, prefix",
        arity: 2,
        f: starts,
    },
    Builtin {
        name: "ends",
        params: "s, suffix",
        arity: 2,
        f: ends,
    },
    Builtin {
        name: "upper",
        params: "s",
        arity: 1,
        f: upper,
    },
    Builtin {
        name: "lower",
        params: "s",
        arity: 1,
        f: lower,
    },
    Builtin {
        name: "ord",
        params: "s",
        arity: 1,
        f: ord,
    },
    Builtin {
        name: "chr",
        params: "n",
        arity: 1,
        f: chr,
    },
];

fn trim(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    Ok(Value::str(str_arg(c, &a, 0)?.trim()))
}

/// Elements are shown like top-level output: strings raw, everything else as literals.
fn join(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let sep = str_arg(c, &a, 1)?;
    let mut out = String::new();
    for (i, v) in finite_arg(c, &a, 0)?.enumerate() {
        if i > 0 {
            out.push_str(sep);
        }
        v.write_display(&mut out);
    }
    Ok(Value::str(out))
}

fn replace(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let s = str_arg(c, &a, 0)?;
    let from = str_arg(c, &a, 1)?;
    let to = str_arg(c, &a, 2)?;
    if from.is_empty() {
        return Err(c.arg_err(1, "a non-empty string to replace", &a[1]));
    }
    Ok(Value::str(s.replace(&**from, to)))
}

fn starts(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    Ok(Value::Bool(
        str_arg(c, &a, 0)?.starts_with(&**str_arg(c, &a, 1)?),
    ))
}

fn ends(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    Ok(Value::Bool(
        str_arg(c, &a, 0)?.ends_with(&**str_arg(c, &a, 1)?),
    ))
}

fn upper(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    Ok(Value::str(str_arg(c, &a, 0)?.to_uppercase()))
}

fn lower(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    Ok(Value::str(str_arg(c, &a, 0)?.to_lowercase()))
}

fn ord(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let s = str_arg(c, &a, 0)?;
    let mut chars = s.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) => Ok(Value::Int(ch as i64)),
        _ => Err(c.arg_err(0, "a single-character str", &a[0])),
    }
}

fn chr(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let n = int_arg(c, &a, 0)?;
    u32::try_from(n)
        .ok()
        .and_then(char::from_u32)
        .map(|ch| Value::str(ch.to_string()))
        .ok_or_else(|| c.arg_err(0, "a valid Unicode code point", &a[0]))
}
