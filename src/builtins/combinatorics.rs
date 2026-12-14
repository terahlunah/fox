//! `perms combs cross`

use super::{Builtin, Ctx, finite_arg, int_arg};
use crate::{
    eval::{Interp, R},
    value::Value,
};

/// `perms` builds every permutation eagerly; past this size the result cannot fit in memory.
const MAX_PERM_LEN: usize = 11;

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "perms",
        params: "xs",
        arity: 1,
        lift: false,
        sig: r#"perms(xs: iter) → list[list]"#,
        doc: r#"All orderings as lists, in positional lexicographic order, so repeated values repeat. At most 11 elements."#,
        example: r#"[1, 2, 3].perms.len  # 6"#,
        f: perms,
    },
    Builtin {
        name: "combs",
        params: "xs, k",
        arity: 2,
        lift: false,
        sig: r#"combs(xs: iter, k: num) → list[list]"#,
        doc: r#"All `k`-element subsets in input order."#,
        example: r#"[1, 2, 3].combs(2)  # [[1, 2], [1, 3], [2, 3]]"#,
        f: combs,
    },
    Builtin {
        name: "cross",
        params: "xs, ys",
        arity: 2,
        lift: false,
        sig: r#"cross(xs: iter, ys: iter) → list[[any, any]]"#,
        doc: r#"Cartesian product as pairs, `xs` varying slowest."#,
        example: r#"[1, 2].cross([3, 4])  # [[1, 3], [1, 4], [2, 3], [2, 4]]"#,
        f: cross,
    },
];

fn permute(xs: &[Value], used: &mut [bool], cur: &mut Vec<Value>, out: &mut Vec<Value>) {
    if cur.len() == xs.len() {
        out.push(Value::list(cur.clone()));
        return;
    }
    for i in 0..xs.len() {
        if !used[i] {
            used[i] = true;
            cur.push(xs[i].clone());
            permute(xs, used, cur, out);
            cur.pop();
            used[i] = false;
        }
    }
}

/// Positions are permuted, not values: duplicates in the input give duplicate permutations.
fn perms(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let xs: Vec<Value> = finite_arg(c, &a, 0)?.collect();
    if xs.len() > MAX_PERM_LEN {
        return Err(c.err(format!(
            "{} elements give too many permutations (the limit is {MAX_PERM_LEN} elements)",
            xs.len()
        )));
    }
    let mut out = Vec::new();
    permute(&xs, &mut vec![false; xs.len()], &mut Vec::new(), &mut out);
    Ok(Value::list(out))
}

fn combine(xs: &[Value], k: usize, start: usize, cur: &mut Vec<Value>, out: &mut Vec<Value>) {
    if cur.len() == k {
        out.push(Value::list(cur.clone()));
        return;
    }
    // Leave room for the elements still needed.
    for i in start..=(xs.len() + cur.len() - k) {
        cur.push(xs[i].clone());
        combine(xs, k, i + 1, cur, out);
        cur.pop();
    }
}

fn combs(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let k = int_arg(c, &a, 1)?;
    let k = usize::try_from(k).map_err(|_| c.arg_err(1, "a non-negative size", &a[1]))?;
    let xs: Vec<Value> = finite_arg(c, &a, 0)?.collect();
    let mut out = Vec::new();
    if k <= xs.len() {
        combine(&xs, k, 0, &mut Vec::new(), &mut out);
    }
    Ok(Value::list(out))
}

fn cross(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let xs: Vec<Value> = finite_arg(c, &a, 0)?.collect();
    let ys: Vec<Value> = finite_arg(c, &a, 1)?.collect();
    let mut out = Vec::with_capacity(xs.len() * ys.len());
    for x in &xs {
        for y in &ys {
            out.push(Value::list(vec![x.clone(), y.clone()]));
        }
    }
    Ok(Value::list(out))
}
