//! `keys vals items get`

use super::{Builtin, Ctx};
use crate::{
    eval::{Interp, R},
    ops::resolve_index,
    value::Value,
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "keys",
        params: "d",
        arity: 1,
        f: keys,
    },
    Builtin {
        name: "vals",
        params: "d",
        arity: 1,
        f: vals,
    },
    Builtin {
        name: "items",
        params: "d",
        arity: 1,
        f: items,
    },
    Builtin {
        name: "get",
        params: "d, k",
        arity: 2,
        f: get,
    },
];

fn dict_arg<'a>(c: &Ctx, a: &'a [Value]) -> Result<&'a crate::value::Dict, crate::eval::Flow> {
    match &a[0] {
        Value::Dict(d) => Ok(d),
        v => Err(c.arg_err(0, "a dict", v)),
    }
}

fn keys(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    Ok(Value::list(dict_arg(c, &a)?.map.keys().cloned().collect()))
}

fn vals(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    Ok(Value::list(
        dict_arg(c, &a)?.map.values().cloned().collect(),
    ))
}

fn items(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let d = dict_arg(c, &a)?;
    Ok(Value::list(
        d.map
            .iter()
            .map(|(k, v)| Value::list(vec![k.clone(), v.clone()]))
            .collect(),
    ))
}

/// Never reads a dict's default; on lists and strings an out-of-bounds index gives nil.
fn get(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    match (&a[0], &a[1]) {
        (Value::Dict(d), k) => Ok(d.map.get(k).cloned().unwrap_or(Value::Nil)),
        (Value::List(l), Value::Int(i)) => Ok(resolve_index(*i, l.len())
            .map(|i| l[i].clone())
            .unwrap_or(Value::Nil)),
        (Value::Str(s), Value::Int(i)) => Ok(resolve_index(*i, s.chars().count())
            .and_then(|i| s.chars().nth(i))
            .map(|ch| Value::str(ch.to_string()))
            .unwrap_or(Value::Nil)),
        (v, _) => Err(c.arg_err(0, "a dict, list or str", v)),
    }
}
