//! `trim join sub starts ends upper lower ord chr`

use super::{Builtin, Ctx, finite_arg, int_arg, sequences::holds, str_arg};
use crate::{
    diag::Diag,
    eval::{Flow, Interp, R},
    value::{Dict, Value},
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
        params: "xs, sep?",
        arity: 2,
        lift: false,
        sig: r#"join(xs: iter, sep?: str) → str"#,
        doc: r#"Joins the elements with `sep` (none when omitted); strings raw, other values as literals."#,
        example: r#"[1, 2, 3].join("-")  # "1-2-3""#,
        f: join,
    },
    Builtin {
        name: "sub",
        params: "x, a, b?",
        arity: 3,
        lift: false,
        sig: r#"sub(x: str | list, a: any | x → bool | dict, b?: any) → str | list"#,
        doc: r#"On a str, replaces every occurrence of `a` with `b` (both strs; an empty `a` is an error). On a list, replaces each element matching `a` with `b`; as in `filter`, a non-function `a` matches the elements equal to it. With a dict instead of `a` and `b`, all its substitutions happen at once: in a str in one left-to-right pass where the longest key wins and replaced text is not rescanned (keys are non-empty strs, values shown like `str`), in a list for each element that is a key. The dict's default is ignored."#,
        example: r#"[1, 0, 2].sub(0, 9)  # [1, 9, 2]"#,
        f: sub,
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
    let sep = if c.argc < 2 { "" } else { str_arg(c, &a, 1)? };
    let mut out = String::new();
    for (i, v) in finite_arg(c, &a, 0)?.enumerate() {
        if i > 0 {
            out.push_str(sep);
        }
        v.write_display(&mut out);
    }
    Ok(Value::str(out))
}

fn sub(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let by_dict = || {
        Diag::new("`sub` takes a dict, or a value and its replacement", c.arg_span(1))
            .primary_text(a[1].describe())
            .hint("`x.sub(a, b)` replaces `a` with `b`; `x.sub([a: b, c: d])` does several substitutions at once")
            .into()
    };
    // The argument count, not nil, tells the dict form from `sub(a, nil)`.
    let subs = match (&a[1], c.argc) {
        (Value::Dict(d), 2) => Some(d),
        (_, 2) | (Value::Dict(_), _) => return Err(by_dict()),
        _ => None,
    };
    match &a[0] {
        Value::Str(s) => Ok(Value::str(match subs {
            Some(d) => sub_many(c, &a[1], d, s)?,
            None => {
                let from = str_arg(c, &a, 1)?;
                let to = str_arg(c, &a, 2)?;
                if from.is_empty() {
                    return Err(c.arg_err(1, "a non-empty string to replace", &a[1]));
                }
                s.replace(&**from, to)
            }
        })),
        l if l.is_list() => {
            let l = l.as_list().unwrap();
            let mut out = Vec::with_capacity(l.len());
            for x in l.iter() {
                out.push(match subs {
                    Some(d) => d.map.get(x).unwrap_or(x).clone(),
                    None if holds(it, c, &a[1], x)? => a[2].clone(),
                    None => x.clone(),
                });
            }
            Ok(Value::list(out))
        }
        v => Err(c.arg_err(0, "a str or list", v)),
    }
}

/// One left-to-right pass, longest key first like `split`, so substituted text is never rescanned.
fn sub_many(c: &Ctx, arg: &Value, d: &Dict, s: &str) -> Result<String, Flow> {
    let mut subs = Vec::with_capacity(d.map.len());
    for (k, v) in &d.map {
        match k {
            Value::Str(k) if !k.is_empty() => {
                let mut text = String::new();
                v.write_display(&mut text);
                subs.push((&**k, text));
            }
            _ => return Err(c.arg_err(1, "a dict with non-empty str keys", arg)),
        }
    }
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        match subs
            .iter()
            .filter(|(k, _)| s[i..].starts_with(*k))
            .max_by_key(|(k, _)| k.len())
        {
            Some((k, text)) => {
                out.push_str(text);
                i += k.len();
            }
            None => {
                let ch = s[i..].chars().next().expect("in bounds");
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    Ok(out)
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
