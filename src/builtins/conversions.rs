//! `str num float list set`

use std::rc::Rc;

use num_bigint::BigInt;

use super::{Builtin, Ctx, finite_arg};
use crate::{
    eval::{Interp, R},
    value::Value,
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "str",
        params: "x",
        arity: 1,
        sig: r#"str(x) → str"#,
        doc: r#"Converts to a str as `print` shows it (strings raw, other values as literals)."#,
        example: r#"[1, "a"].str  # "[1, \"a\"]""#,
        f: to_str,
    },
    Builtin {
        name: "num",
        params: "x",
        arity: 1,
        sig: r#"num(x) → num"#,
        doc: r#"Parses a str as an integer or float (surrounding whitespace allowed); a num passes through. Anything else is an error."#,
        example: r#""42".num  # 42"#,
        f: to_num,
    },
    Builtin {
        name: "float",
        params: "x",
        arity: 1,
        sig: r#"float(x) → num"#,
        doc: r#"Converts to a float (parsing a str); a value beyond the float range is an error."#,
        example: r#""3".float  # 3.0"#,
        f: to_float,
    },
    Builtin {
        name: "list",
        params: "xs",
        arity: 1,
        sig: r#"list(xs) → list"#,
        doc: r#"Collects any finite iterable into a list (a dict gives its keys, a range its numbers)."#,
        example: r#"(1..4).list  # [1, 2, 3]"#,
        f: to_list,
    },
    Builtin {
        name: "set",
        params: "xs",
        arity: 1,
        sig: r#"set(xs) → set"#,
        doc: r#"Collects any finite iterable into a set."#,
        example: r#"[1, 2, 1].set  # @[1, 2]"#,
        f: to_set,
    },
];

fn to_str(_: &mut Interp, _: &Ctx, a: Vec<Value>) -> R {
    Ok(match &a[0] {
        Value::Str(_) => a[0].clone(),
        v => Value::str(v.display()),
    })
}

fn parse_num(s: &str) -> Option<Value> {
    let s = s.trim();
    s.parse::<i64>().map(Value::Int).ok().or_else(|| {
        // Only plain digits: `parse::<f64>` would turn a long digit string into an inexact float.
        let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            return s.parse::<BigInt>().ok().map(Value::big);
        }
        s.parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .map(Value::Float)
    })
}

fn to_num(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    match &a[0] {
        Value::Int(_) | Value::Big(_) | Value::Float(_) => Ok(a[0].clone()),
        Value::Str(s) => {
            parse_num(s).ok_or_else(|| c.arg_err(0, "a string holding a number", &a[0]))
        }
        v => Err(c.arg_err(0, "a num or a str", v)),
    }
}

/// An integer as a float; a value beyond the float range is an error rather than infinity.
fn finite_float(c: &Ctx, v: &Value) -> R {
    v.as_f64()
        .filter(|f| f.is_finite())
        .map(Value::Float)
        .ok_or_else(|| c.arg_err(0, "an integer within the float range", v))
}

fn to_float(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    match &a[0] {
        Value::Int(_) | Value::Big(_) => finite_float(c, &a[0]),
        Value::Float(_) => Ok(a[0].clone()),
        Value::Str(s) => match parse_num(s) {
            Some(v @ (Value::Int(_) | Value::Big(_))) => finite_float(c, &v),
            Some(v) => Ok(v),
            None => Err(c.arg_err(0, "a string holding a number", &a[0])),
        },
        v => Err(c.arg_err(0, "a num or a str", v)),
    }
}

fn to_list(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    if let Value::List(_) = &a[0] {
        return Ok(a[0].clone());
    }
    Ok(Value::list(finite_arg(c, &a, 0)?.collect()))
}

fn to_set(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    if let Value::Set(_) = &a[0] {
        return Ok(a[0].clone());
    }
    Ok(Value::Set(Rc::new(finite_arg(c, &a, 0)?.collect())))
}
