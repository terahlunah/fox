//! `group freq uniq`

use std::rc::Rc;

use indexmap::{IndexMap, IndexSet};

use super::{Builtin, Ctx, finite_arg, func_arg};
use crate::{
    eval::{Interp, R},
    value::{Dict, Value},
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "group",
        params: "xs, f",
        arity: 2,
        f: group,
    },
    Builtin {
        name: "freq",
        params: "xs",
        arity: 1,
        f: freq,
    },
    Builtin {
        name: "uniq",
        params: "xs",
        arity: 1,
        f: uniq,
    },
];

fn dict(map: IndexMap<Value, Value>) -> Value {
    Value::Dict(Rc::new(Dict { map, default: None }))
}

fn group(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let f = func_arg(c, &a, 1)?;
    let mut groups: IndexMap<Value, Vec<Value>> = IndexMap::new();
    for x in finite_arg(c, &a, 0)? {
        let k = it.call_cb(f, vec![x.clone()], c)?;
        groups.entry(k).or_default().push(x);
    }
    Ok(dict(
        groups
            .into_iter()
            .map(|(k, v)| (k, Value::list(v)))
            .collect(),
    ))
}

fn freq(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let mut counts: IndexMap<Value, i64> = IndexMap::new();
    for x in finite_arg(c, &a, 0)? {
        *counts.entry(x).or_default() += 1;
    }
    Ok(dict(
        counts
            .into_iter()
            .map(|(k, n)| (k, Value::Int(n)))
            .collect(),
    ))
}

fn uniq(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let seen: IndexSet<Value> = finite_arg(c, &a, 0)?.collect();
    Ok(Value::list(seen.into_iter().collect()))
}
