//! `group freq uniq`

use std::rc::Rc;

use super::{Builtin, Ctx, finite_arg, func_arg, optional_fn, rebuilt};
use crate::{
    eval::{Interp, R},
    value::{Dict, VMap, VSet, Value},
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "group",
        params: "xs, f",
        arity: 2,
        lift: false,
        sig: r#"group(xs: iter, f: x → any) → dict[any, list]"#,
        doc: r#"A dict from `f(x)` to the list of elements with that key, in first-seen order."#,
        example: r#"[1, 2, 3, 4].group({$%2})  # [1: [1, 3], 0: [2, 4]]"#,
        f: group,
    },
    Builtin {
        name: "freq",
        params: "xs",
        arity: 1,
        lift: false,
        sig: r#"freq(xs: iter) → dict[any, num]"#,
        doc: r#"A dict from each element to how often it occurs, in first-seen order."#,
        example: r#""abca".freq  # ["a": 2, "b": 1, "c": 1]"#,
        f: freq,
    },
    Builtin {
        name: "uniq",
        params: "xs, f?",
        arity: 2,
        lift: false,
        sig: r#"uniq(xs: iter, f?: x → any) → list | str | set | dict"#,
        doc: r#"The elements without duplicates, first occurrences in order; with `f`, the first element of each key `f(x)` (on a dict `f` gets the `[k, v]` pair). A str gives a str, a set a set, a dict a dict (default kept), anything else a list."#,
        example: r#"[1, 2, 1, 3].uniq  # [1, 2, 3]"#,
        f: uniq,
    },
];

fn dict(map: VMap<Value>) -> Value {
    Value::Dict(Rc::new(Dict { map, default: None }))
}

fn group(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let f = func_arg(c, &a, 1)?;
    let mut groups: VMap<Vec<Value>> = Default::default();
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
    let mut counts: VMap<i64> = Default::default();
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

fn uniq(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let Some(f) = optional_fn(c, &a, 1)? else {
        let seen: VSet = finite_arg(c, &a, 0)?.collect();
        return Ok(rebuilt(&a[0], seen.into_iter().collect()));
    };
    let mut keys = VSet::default();
    let mut out = Vec::new();
    for x in finite_arg(c, &a, 0)? {
        if keys.insert(it.call_cb(f, vec![x.clone()], c)?) {
            out.push(x);
        }
    }
    Ok(rebuilt(&a[0], out))
}
