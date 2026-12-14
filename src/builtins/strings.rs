//! `trim join replace`

use super::{Builtin, Ctx, finite_arg, str_arg};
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
