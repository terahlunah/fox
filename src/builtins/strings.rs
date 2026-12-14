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
        lift: true,
        sig: r#"trim(s: str) → str"#,
        doc: r#"Removes whitespace at both ends."#,
        example: r#""  hi ".trim  # "hi""#,
        f: trim,
    },
    Builtin {
        name: "join",
        params: "xs, sep",
        arity: 2,
        lift: false,
        sig: r#"join(xs: iter, sep: str) → str"#,
        doc: r#"Joins the elements with `sep`; strings raw, other values as literals."#,
        example: r#"[1, 2, 3].join("-")  # "1-2-3""#,
        f: join,
    },
    Builtin {
        name: "replace",
        params: "s, a, b",
        arity: 3,
        lift: true,
        sig: r#"replace(s: str, a: str, b: str) → str"#,
        doc: r#"Replaces every occurrence of `a` with `b`; an empty `a` is an error."#,
        example: r#""aXbX".replace("X", "-")  # "a-b-""#,
        f: replace,
    },
    Builtin {
        name: "starts",
        params: "s, prefix",
        arity: 2,
        lift: true,
        sig: r#"starts(s: str, prefix: str) → bool"#,
        doc: r#"True if `s` begins with `prefix`."#,
        example: r#""hello".starts("he")  # true"#,
        f: starts,
    },
    Builtin {
        name: "ends",
        params: "s, suffix",
        arity: 2,
        lift: true,
        sig: r#"ends(s: str, suffix: str) → bool"#,
        doc: r#"True if `s` ends with `suffix`."#,
        example: r#""hello".ends("lo")  # true"#,
        f: ends,
    },
    Builtin {
        name: "upper",
        params: "s",
        arity: 1,
        lift: true,
        sig: r#"upper(s: str) → str"#,
        doc: r#"Upper-cases `s`."#,
        example: r#""abc".upper  # "ABC""#,
        f: upper,
    },
    Builtin {
        name: "lower",
        params: "s",
        arity: 1,
        lift: true,
        sig: r#"lower(s: str) → str"#,
        doc: r#"Lower-cases `s`."#,
        example: r#""ABC".lower  # "abc""#,
        f: lower,
    },
    Builtin {
        name: "ord",
        params: "s",
        arity: 1,
        lift: true,
        sig: r#"ord(s: str) → num"#,
        doc: r#"The code point of a one-character str; any other length is an error."#,
        example: r#""a".ord  # 97"#,
        f: ord,
    },
    Builtin {
        name: "chr",
        params: "n",
        arity: 1,
        lift: true,
        sig: r#"chr(n: num) → str"#,
        doc: r#"The one-character str for a code point; an invalid code point is an error."#,
        example: r#"(97).chr  # "a""#,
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
