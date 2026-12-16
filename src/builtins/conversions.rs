//! `str num float list dict set`

use std::rc::Rc;

use num_bigint::BigInt;

use super::{Builtin, Ctx, finite_arg, int_arg, parsing::scan_ints};
use crate::{
    diag::Diag,
    eval::{Flow, Interp, R},
    value::{Dict, VMap, Value},
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "str",
        params: "x, base?",
        arity: 2,
        lift: false,
        sig: r#"str(x: any, base?: num) → str"#,
        doc: r#"Converts to a str as `print` shows it (strings raw, other values as literals). With `base` (2 to 36), `x` must be an integer and is written in that base with lowercase digits and a `-` for negatives."#,
        example: r#"[1, "a"].str  # "[1, \"a\"]""#,
        f: to_str,
    },
    Builtin {
        name: "num",
        params: "x, base?",
        arity: 2,
        lift: true,
        sig: r#"num(x: str | num | bool, base?: num) → num"#,
        doc: r#"Parses a whole str (surrounding whitespace ignored) as an integer or float; a num passes through; `true` is 1 and `false` is 0. A str that is not exactly one number is an error: `nums` extracts the numbers of a text. With `base` (2 to 36), `x` must be a str of digits in that base (any case, optional leading `-`), parsed as an integer of any size."#,
        example: r#""42".num  # 42"#,
        f: to_num,
    },
    Builtin {
        name: "float",
        params: "x",
        arity: 1,
        lift: false,
        sig: r#"float(x: str | num) → num"#,
        doc: r#"Converts to a float (parsing a str); a value beyond the float range is an error."#,
        example: r#""3".float  # 3.0"#,
        f: to_float,
    },
    Builtin {
        name: "list",
        params: "xs",
        arity: 1,
        lift: false,
        sig: r#"list(xs: iter) → list"#,
        doc: r#"Collects any finite iterable into a list (a dict gives its `[k, v]` pairs, a range its numbers)."#,
        example: r#"(1..4).list  # [1, 2, 3]"#,
        f: to_list,
    },
    Builtin {
        name: "dict",
        params: "xs",
        arity: 1,
        lift: false,
        sig: r#"dict(xs: iter[[any, any]]) → dict"#,
        doc: r#"Builds a dict from `[key, value]` pairs; the last of equal keys wins. A dict passes through unchanged (default kept). An element that is not a 2-element list is an error."#,
        example: r#"["x", "y"].zip([1, 2]).dict  # ["x": 1, "y": 2]"#,
        f: to_dict,
    },
    Builtin {
        name: "set",
        params: "xs",
        arity: 1,
        lift: false,
        sig: r#"set(xs: iter) → set"#,
        doc: r#"Collects any finite iterable into a set."#,
        example: r#"[1, 2, 1].set  # &[1, 2]"#,
        f: to_set,
    },
];

/// The `base` argument, `None` when omitted.
fn base_arg(c: &Ctx, a: &[Value]) -> Result<Option<u32>, Flow> {
    if matches!(a[1], Value::Nil) {
        return Ok(None);
    }
    match int_arg(c, a, 1)? {
        n @ 2..=36 => Ok(Some(n as u32)),
        _ => Err(c.arg_err(1, "a base from 2 to 36", &a[1])),
    }
}

fn to_str(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    if let Some(base) = base_arg(c, &a)? {
        return match a[0].to_bigint() {
            Some(n) => Ok(Value::str(n.to_str_radix(base))),
            None => Err(c.arg_err(0, "an integer when a base is given", &a[0])),
        };
    }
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

/// An integer written in `base`: digits of any case, an optional leading `-`, no other characters.
fn parse_radix(s: &str, base: u32) -> Option<Value> {
    let s = s.trim();
    let digits = s.strip_prefix('-').unwrap_or(s);
    if digits.is_empty() || !digits.chars().all(|ch| ch.is_digit(base)) {
        return None;
    }
    match i64::from_str_radix(s, base) {
        Ok(n) => Some(Value::Int(n)),
        Err(_) => {
            let n = BigInt::parse_bytes(digits.as_bytes(), base)?;
            Some(Value::big(if s.starts_with('-') { -n } else { n }))
        }
    }
}

fn to_num(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    if let Some(base) = base_arg(c, &a)? {
        let Value::Str(s) = &a[0] else {
            return Err(c.arg_err(0, "a str when a base is given", &a[0]));
        };
        return parse_radix(s, base)
            .ok_or_else(|| c.arg_err(0, &format!("a str of base-{base} digits"), &a[0]));
    }
    match &a[0] {
        Value::Int(_) | Value::Big(_) | Value::Float(_) => Ok(a[0].clone()),
        Value::Bool(b) => Ok(Value::Int(i64::from(*b))),
        Value::Str(s) => parse_num(s).ok_or_else(|| {
            let d = c.arg_diag(0, "a string holding exactly one number", &a[0]);
            match scan_ints(s).len() {
                // Most often a blank line separating blocks of `lines`.
                0 if s.trim().is_empty() => d.hint(
                    "the str is empty (a blank line?): split blocks with `paras`, or skip it with `filter`",
                ),
                0 => d,
                1 => d.hint("the str has other text around its number: `nums` extracts it"),
                _ => d.hint("the str holds several numbers: use `nums`"),
            }
            .into()
        }),
        v => Err(c.arg_err(0, "a num, a str or a bool", v)),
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
    if a[0].is_list() {
        return Ok(a[0].clone());
    }
    Ok(Value::list(finite_arg(c, &a, 0)?.collect()))
}

fn to_dict(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    if let Value::Dict(_) = &a[0] {
        return Ok(a[0].clone());
    }
    let mut map = VMap::default();
    for (i, x) in finite_arg(c, &a, 0)?.enumerate() {
        match x.as_list() {
            Some(kv) if kv.len() == 2 => {
                map.insert(kv[0].clone(), kv[1].clone());
            }
            _ => {
                return Err(Diag::new(
                    format!("`dict` expects `[key, value]` pairs, found {}", x.type_name()),
                    c.arg_span(0),
                )
                .primary_text(format!("element {i} is {}", x.describe()))
                .hint("every element must be a list of exactly 2 items, e.g. from `zip` or `map({[k, v]})`")
                .into());
            }
        }
    }
    Ok(Value::Dict(Rc::new(Dict { map, default: None })))
}

fn to_set(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    if let Value::Set(_) = &a[0] {
        return Ok(a[0].clone());
    }
    Ok(Value::Set(Rc::new(finite_arg(c, &a, 0)?.collect())))
}
