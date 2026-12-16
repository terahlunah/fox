//! `map filter reduce fold acc sum mean prod min max count any all find sort rev rot take drop rep flat
//! len enum zip step transpose windows chunks idx del ins`

use std::{cmp::Ordering, rc::Rc};

use super::{Builtin, Ctx, finite_arg, func_arg, int_arg, iter_arg, rebuilt};
use crate::{
    ast::BinOp,
    diag::Diag,
    eval::{Flow, Interp, R},
    ops,
    value::{RangeVal, Value},
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "map",
        params: "xs, f",
        arity: 2,
        lift: false,
        sig: r#"map(xs: iter, f: x → any) → list"#,
        doc: r#"A list of `f(x)` for each element. Needs a finite sequence."#,
        example: r#"[1, 2, 3].map(.*2)  # [2, 4, 6]"#,
        f: map,
    },
    Builtin {
        name: "filter",
        params: "xs, f",
        arity: 2,
        lift: false,
        sig: r#"filter(xs: iter, f: any | x → bool) → list | str | set | dict"#,
        doc: r#"The elements for which `f(x)` is true. A str gives a str, a set a set, a dict a dict (`f` gets the `[k, v]` pair, the default is kept). A non-function `f` keeps the elements equal to it. A predicate returning a function is an error."#,
        example: r#"[1, 5, 2, 7].filter(.>2)  # [5, 7]"#,
        f: filter,
    },
    Builtin {
        name: "reject",
        params: "xs, f",
        arity: 2,
        lift: false,
        sig: r#"reject(xs: iter, f: any | x → bool) → list | str | set | dict"#,
        doc: r#"The complement of `filter`: the elements for which `f(x)` is false. A non-function `f` removes the elements equal to it, e.g. the `nil`s of failed `scan`s."#,
        example: r#"[1, nil, 2].reject(nil)  # [1, 2]"#,
        f: reject,
    },
    Builtin {
        name: "reduce",
        params: "xs, f",
        arity: 2,
        lift: false,
        sig: r#"reduce(xs: iter, f: (acc, x) → any) → any"#,
        doc: r#"Folds with `f(acc, x)`, starting from the first element. An empty sequence is an error; use `fold`."#,
        example: r#"[1, 2, 3].reduce(.+)  # 6"#,
        f: reduce,
    },
    Builtin {
        name: "fold",
        params: "xs, init, f",
        arity: 3,
        lift: false,
        sig: r#"fold(xs: iter, init: any, f: (acc, x) → any) → any"#,
        doc: r#"Folds with `f(acc, x)` from `init`; works on empty sequences."#,
        example: r#"[1, 2, 3].fold(10, .+)  # 16"#,
        f: fold,
    },
    Builtin {
        name: "acc",
        params: "xs, init, f",
        arity: 3,
        lift: false,
        sig: r#"acc(xs: iter, init: any, f: (acc, x) → any) → list"#,
        doc: r#"Like `fold`, but returns every intermediate accumulator, starting with `init`: `len(xs) + 1` elements, `[init]` for an empty sequence. Prefix sums: `p = xs.acc(0, .+)`, then `sum(xs[a..b]) == p[b] - p[a]`. Walks: `moves.acc([0, 0], .+)` gives every position, the start included. Needs a finite sequence."#,
        example: r#"[3, 1, 4].acc(0, .+)  # [0, 3, 4, 8]"#,
        f: acc,
    },
    Builtin {
        name: "sum",
        params: "xs, f?",
        arity: 2,
        lift: false,
        sig: r#"sum(xs: iter[num | list], f?: x → num | list) → num | list"#,
        doc: r#"Adds the elements with `+` (element-wise for lists); with `f`, adds `f(x)` instead. An empty sequence gives 0."#,
        example: r#"["ab", "cde"].sum(len)  # 5"#,
        f: sum,
    },
    Builtin {
        name: "mean",
        params: "xs, f?",
        arity: 2,
        lift: false,
        sig: r#"mean(xs: iter[num | list], f?: x → num | list) → num | list"#,
        doc: r#"The sum divided by the count with `//`, so always a float (element-wise for lists); with `f`, the mean of `f(x)`. An empty sequence is an error."#,
        example: r#"[1, 2, 3, 4].mean  # 2.5"#,
        f: mean,
    },
    Builtin {
        name: "prod",
        params: "xs, f?",
        arity: 2,
        lift: false,
        sig: r#"prod(xs: iter[num], f?: x → num) → num"#,
        doc: r#"Multiplies the elements with `*`; with `f`, multiplies `f(x)` instead. An empty sequence gives 1."#,
        example: r#"(1..=5).prod  # 120"#,
        f: prod,
    },
    Builtin {
        name: "min",
        params: "xs, f?",
        arity: 2,
        lift: false,
        sig: r#"min(xs: iter | any, f?: x → any | any) → any"#,
        doc: r#"The smallest element (numbers, strings and lists of those compare); with `f`, the element with the smallest `f(x)`, the first on ties. An empty sequence is an error. With a second argument that is not a function, the smaller of the two values: `a.min(b)`."#,
        example: r#"["bb", "a", "ccc"].min(len)  # "a""#,
        f: min,
    },
    Builtin {
        name: "max",
        params: "xs, f?",
        arity: 2,
        lift: false,
        sig: r#"max(xs: iter | any, f?: x → any | any) → any"#,
        doc: r#"The largest element; with `f`, the element with the largest `f(x)`, the first on ties. An empty sequence is an error. With a second argument that is not a function, the larger of the two values: `a.max(b)`."#,
        example: r#"["b", "c", "a"].max  # "c""#,
        f: max,
    },
    Builtin {
        name: "count",
        params: "xs, f",
        arity: 2,
        lift: false,
        sig: r#"count(xs: iter, f: any | x → bool) → num"#,
        doc: r#"How many elements satisfy `f`; a non-function `f` counts the elements equal to it."#,
        example: r#"[1, 5, 2, 7].count(.>2)  # 2"#,
        f: count,
    },
    Builtin {
        name: "any",
        params: "xs, f",
        arity: 2,
        lift: false,
        sig: r#"any(xs: iter, f: any | x → bool) → bool"#,
        doc: r#"True if some element satisfies `f` (or equals it, if it is not a function). Stops early, so it works on unbounded ranges."#,
        example: r#"(1..).any(.>10)  # true"#,
        f: any,
    },
    Builtin {
        name: "all",
        params: "xs, f",
        arity: 2,
        lift: false,
        sig: r#"all(xs: iter, f: any | x → bool) → bool"#,
        doc: r#"True if every element satisfies `f` (or equals it, if it is not a function). Stops early."#,
        example: r#"[2, 4].all({$%2 == 0})  # true"#,
        f: all,
    },
    Builtin {
        name: "find",
        params: "xs, f",
        arity: 2,
        lift: false,
        sig: r#"find(xs: iter, f: any | x → bool) → any"#,
        doc: r#"The first element satisfying `f` (or equal to it, if it is not a function), or `nil`. Stops early, so it works on unbounded ranges."#,
        example: r#"(1..).find({$*$ > 50})  # 8"#,
        f: find,
    },
    Builtin {
        name: "sort",
        params: "xs, f?",
        arity: 2,
        lift: false,
        sig: r#"sort(xs: iter, f?: x → any) → list | str | set | dict"#,
        doc: r#"Stable ascending sort, by the key `f(x)` when given (on a dict `f` gets the `[k, v]` pair). A str gives a str, a set a set, a dict a dict (by key without `f`; `d.sort(.[1])` orders by value; default kept), anything else a list. Mixed types are an error."#,
        example: r#"["bb", "a", "ccc"].sort(len)  # ["a", "bb", "ccc"]"#,
        f: sort,
    },
    Builtin {
        name: "rev",
        params: "xs",
        arity: 1,
        lift: false,
        sig: r#"rev(xs: iter) → list | str | set | range | dict"#,
        doc: r#"Reverses a sequence: a str gives a str, a set a set, a range a range (counting down), a dict a dict, anything else a list."#,
        example: r#"[1, 2, 3].rev  # [3, 2, 1]"#,
        f: rev,
    },
    Builtin {
        name: "rot",
        params: "xs, k",
        arity: 2,
        lift: false,
        sig: r#"rot(xs: list | str, k: num) → list | str"#,
        doc: r#"Rotates left by `k`: the element at index `k` becomes the first. A negative `k` rotates right (`rot(-1)` moves the last element to the front); `k` wraps around the length. A str gives a str."#,
        example: r#"[1, 2, 3, 4, 5].rot(2)  # [3, 4, 5, 1, 2]"#,
        f: rot,
    },
    Builtin {
        name: "take",
        params: "xs, n",
        arity: 2,
        lift: false,
        sig: r#"take(xs: iter, n: num) → list | str | set | dict"#,
        doc: r#"The first `n` elements (a str gives a str, a set a set, a dict a dict). A negative `n` takes the last `-n` elements, like `xs[-n..]`; it needs a finite sequence. A positive `n` stops early, so `(0..).take(n)` works."#,
        example: r#"[1, 2, 3, 4].take(-2)  # [3, 4]"#,
        f: take,
    },
    Builtin {
        name: "drop",
        params: "xs, n",
        arity: 2,
        lift: false,
        sig: r#"drop(xs: iter, n: num) → list | str | set | range | dict"#,
        doc: r#"All but the first `n` elements (a str gives a str, a set a set, a range stays a range, a dict a dict). A negative `n` drops the last `-n` elements instead, like `xs[..-n]`; it needs a finite sequence."#,
        example: r#"[1, 2, 3, 4].drop(2)  # [3, 4]"#,
        f: drop,
    },
    Builtin {
        name: "rep",
        params: "v, n",
        arity: 2,
        lift: false,
        sig: r#"rep(v: any, n: num) → list"#,
        doc: r#"A list of `n` copies of `v`; a negative `n` is an error. To repeat a str into a str, use `s * n`."#,
        example: r#"0.rep(3)  # [0, 0, 0]"#,
        f: rep,
    },
    Builtin {
        name: "flat",
        params: "xs, n?",
        arity: 2,
        lift: false,
        sig: r#"flat(xs: iter, n?: num) → list"#,
        doc: r#"Splices the list elements `n` levels deep (default 1); every other element (str, set, range, dict) is kept as is. A dict's `[k, v]` pairs are lists, so they are spliced. A negative `n` is an error."#,
        example: r#"[[1, 2], 3, [], [4]].flat  # [1, 2, 3, 4]"#,
        f: flat,
    },
    Builtin {
        name: "len",
        params: "xs",
        arity: 1,
        lift: false,
        sig: r#"len(xs: iter) → num"#,
        doc: r#"The number of elements, or characters of a str; an unbounded range is an error."#,
        example: r#""héllo".len  # 5"#,
        f: len,
    },
    Builtin {
        name: "enum",
        params: "xs",
        arity: 1,
        lift: false,
        sig: r#"enum(xs: iter) → list[[num, any]]"#,
        doc: r#"`[i, x]` pairs, counting from 0."#,
        example: r#"["a", "b"].enum  # [[0, "a"], [1, "b"]]"#,
        f: enumerate,
    },
    Builtin {
        name: "zip",
        params: "xs, ys",
        arity: 2,
        lift: false,
        sig: r#"zip(xs: iter, ys: iter) → list[[any, any]]"#,
        doc: r#"`[x, y]` pairs by position, up to the shorter sequence. (`cross` pairs everything with everything.)"#,
        example: r#"[1, 2, 3].zip([4, 5])  # [[1, 4], [2, 5]]"#,
        f: zip,
    },
    Builtin {
        name: "step",
        params: "xs, n",
        arity: 2,
        lift: false,
        sig: r#"step(xs: iter, n: num) → list | range"#,
        doc: r#"Every `n`-th element, starting with the first; on a range the result is still a range. `n` must be at least 1."#,
        example: r#"[1, 2, 3, 4, 5].step(2)  # [1, 3, 5]"#,
        f: step,
    },
    Builtin {
        name: "transpose",
        params: "xs",
        arity: 1,
        lift: false,
        sig: r#"transpose(xs: list[list | str]) → list[list | str]"#,
        doc: r#"Rows become columns. A list of lists gives lists, a list of strings gives strings. Rows of different lengths, or a mix of lists and strings, are an error."#,
        example: r#"[[1, 2], [3, 4]].transpose  # [[1, 3], [2, 4]]"#,
        f: transpose,
    },
    Builtin {
        name: "windows",
        params: "xs, n",
        arity: 2,
        lift: false,
        sig: r#"windows(xs: iter, n: num) → list[list | str]"#,
        doc: r#"Every run of `n` consecutive elements, sliding by one; empty if `n` exceeds the length. Strings give strings. `n` must be at least 1."#,
        example: r#"[1, 2, 3].windows(2)  # [[1, 2], [2, 3]]"#,
        f: windows,
    },
    Builtin {
        name: "chunks",
        params: "xs, n, pad?",
        arity: 3,
        lift: false,
        sig: r#"chunks(xs: iter, n: num, pad?: any) → list[list | str]"#,
        doc: r#"Consecutive pieces of `n` elements; the last may be shorter, unless `pad` is given: it is then filled up to `n` with copies of `pad` (`nil` included). Strings give strings. `n` must be at least 1."#,
        example: r#"[1, 2, 3].chunks(2, 0)  # [[1, 2], [3, 0]]"#,
        f: chunks,
    },
    Builtin {
        name: "idx",
        params: "xs, x",
        arity: 2,
        lift: false,
        sig: r#"idx(xs: list | str | dict, x: any) → num | nil"#,
        doc: r#"The first match, or `nil`. A list: index of the element. A str: character index of the substring `x`. A dict: the first key whose value is `x`."#,
        example: r#""hello".idx("ll")  # 2"#,
        f: idx,
    },
    Builtin {
        name: "del",
        params: "c, k",
        arity: 2,
        lift: false,
        sig: r#"del(c: list | dict | set, k: any) → list | dict | set"#,
        doc: r#"Removes by address, the thing you would index with, and returns the result. A list: the element at index `k` (negative counts from the end; out of range is an error). A dict: the key `k`, keeping the default. A set: the element `k`. A missing dict key or set element leaves it unchanged."#,
        example: r#"[10, 20, 30].del(1)  # [10, 30]"#,
        f: del,
    },
    Builtin {
        name: "ins",
        params: "xs, i, v",
        arity: 3,
        lift: false,
        sig: r#"ins(xs: list, i: num, v: any) → list"#,
        doc: r#"Inserts `v` so that it ends up at index `i`; `i` may equal the length (append). A negative `i` counts from the end as in indexing, so `-1` inserts before the last element. Outside `-len..=len` is an error."#,
        example: r#"[10, 30].ins(1, 20)  # [10, 20, 30]"#,
        f: ins,
    },
];

fn map(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let f = func_arg(c, &a, 1)?;
    let mut out = Vec::new();
    for x in finite_arg(c, &a, 0)? {
        out.push(it.call_cb(f, vec![x], c)?);
    }
    Ok(Value::list(out))
}

/// A predicate argument: a function is called and its result judged; any other value matches
/// the elements equal to it.
pub(super) fn holds(it: &mut Interp, c: &Ctx, pred: &Value, x: &Value) -> Result<bool, Flow> {
    match pred {
        Value::Func(_) => c.truth(&it.call_cb(pred, vec![x.clone()], c)?),
        v => Ok(v == x),
    }
}

/// `filter` keeps the elements whose verdict is `keep`; `reject` is the same with `keep` false.
fn select(it: &mut Interp, c: &Ctx, a: &[Value], keep: bool) -> R {
    let mut out = Vec::new();
    for x in finite_arg(c, a, 0)? {
        if holds(it, c, &a[1], &x)? == keep {
            out.push(x);
        }
    }
    Ok(rebuilt(&a[0], out))
}

fn filter(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    select(it, c, &a, true)
}

fn reject(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    select(it, c, &a, false)
}

fn flat(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let n = match a.get(1) {
        None | Some(Value::Nil) => 1,
        Some(_) => {
            let n = int_arg(c, &a, 1)?;
            usize::try_from(n).map_err(|_| c.arg_err(1, "a non-negative depth", &a[1]))?
        }
    };
    let mut out = Vec::new();
    for x in finite_arg(c, &a, 0)? {
        splice(x, n, &mut out);
    }
    Ok(Value::list(out))
}

fn splice(x: Value, depth: usize, out: &mut Vec<Value>) {
    match x.as_list() {
        Some(l) if depth > 0 => l.iter().for_each(|y| splice(y.clone(), depth - 1, out)),
        _ => out.push(x),
    }
}

fn reduce(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let f = func_arg(c, &a, 1)?;
    let mut xs = finite_arg(c, &a, 0)?;
    let Some(mut acc) = xs.next() else {
        return Err(Diag::new("`reduce` of an empty sequence", c.site)
            .hint("`fold(init, f)` takes a starting value and also works on empty sequences")
            .into());
    };
    for x in xs {
        acc = it.call_cb(f, vec![acc, x], c)?;
    }
    Ok(acc)
}

fn fold(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let f = func_arg(c, &a, 2)?;
    let mut acc = a[1].clone();
    for x in finite_arg(c, &a, 0)? {
        acc = it.call_cb(f, vec![acc, x], c)?;
    }
    Ok(acc)
}

fn acc(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let f = func_arg(c, &a, 2)?;
    let xs = finite_arg(c, &a, 0)?;
    let mut out = Vec::with_capacity(xs.size_hint().0 + 1);
    out.push(a[1].clone());
    for x in xs {
        let next = it.call_cb(f, vec![out[out.len() - 1].clone(), x], c)?;
        out.push(next);
    }
    Ok(Value::list(out))
}

/// Folds the elements (or `f(x)` when argument 1 is a function) with `op`; also gives the count.
fn combine(
    it: &mut Interp,
    c: &Ctx,
    a: &[Value],
    op: BinOp,
) -> Result<(Option<Value>, usize), Flow> {
    let f = match a.get(1) {
        Some(Value::Nil) | None => None,
        Some(_) => Some(func_arg(c, a, 1)?),
    };
    let mut acc: Option<Value> = None;
    let mut n = 0;
    for x in finite_arg(c, a, 0)? {
        let x = match f {
            Some(f) => it.call_cb(f, vec![x], c)?,
            None => x,
        };
        n += 1;
        acc = Some(match acc {
            None => x,
            Some(p) => ops::binary(op, &p, &x).map_err(|e| c.op_err(op, e))?,
        });
    }
    Ok((acc, n))
}

fn sum(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    Ok(combine(it, c, &a, BinOp::Add)?.0.unwrap_or(Value::Int(0)))
}

fn mean(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let (Some(total), n) = combine(it, c, &a, BinOp::Add)? else {
        return Err(c.err("empty sequence has no mean"));
    };
    let n = Value::Int(i64::try_from(n).expect("count fits i64"));
    ops::binary(BinOp::FDiv, &total, &n).map_err(|e| c.op_err(BinOp::FDiv, e))
}

fn prod(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    Ok(combine(it, c, &a, BinOp::Mul)?.0.unwrap_or(Value::Int(1)))
}

fn incomparable(c: &Ctx, x: &Value, y: &Value) -> Flow {
    Diag::new(
        format!(
            "`{}` cannot compare {} and {}",
            c.name,
            x.type_name(),
            y.type_name()
        ),
        c.site,
    )
    .hint("numbers, strings, bools and lists of those can be ordered; other types cannot")
    .into()
}

/// The element with the extreme key (the element itself without `f`); the first one on ties.
fn extreme(it: &mut Interp, c: &Ctx, a: &[Value], want: Ordering) -> R {
    // A second argument that is not a function is a value to compare with, not a key.
    if c.argc == 2 && !matches!(a[1], Value::Func(_)) {
        return match a[1].compare(&a[0]) {
            Some(o) if o == want => Ok(a[1].clone()),
            Some(_) => Ok(a[0].clone()),
            None => Err(incomparable(c, &a[0], &a[1])),
        };
    }
    let f = optional_fn(c, a, 1)?;
    let mut best: Option<(Value, Value)> = None;
    for x in finite_arg(c, a, 0)? {
        let key = match f {
            Some(f) => it.call_cb(f, vec![x.clone()], c)?,
            None => x.clone(),
        };
        best = Some(match best {
            None => (key, x),
            Some(b) => match key.compare(&b.0) {
                Some(o) if o == want => (key, x),
                Some(_) => b,
                None => return Err(incomparable(c, &key, &b.0)),
            },
        });
    }
    best.map(|(_, x)| x)
        .ok_or_else(|| c.err("empty sequence has no element to pick"))
}

/// A function argument that may be omitted (nil).
fn optional_fn<'a>(c: &Ctx, a: &'a [Value], i: usize) -> Result<Option<&'a Value>, Flow> {
    match &a[i] {
        Value::Nil => Ok(None),
        _ => func_arg(c, a, i).map(Some),
    }
}

fn min(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    extreme(it, c, &a, Ordering::Less)
}

fn max(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    extreme(it, c, &a, Ordering::Greater)
}

fn count(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let mut n = 0i64;
    for x in finite_arg(c, &a, 0)? {
        if holds(it, c, &a[1], &x)? {
            n += 1;
        }
    }
    Ok(Value::Int(n))
}

fn any(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    for x in iter_arg(c, &a, 0)? {
        if holds(it, c, &a[1], &x)? {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(false))
}

fn all(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    for x in iter_arg(c, &a, 0)? {
        if !holds(it, c, &a[1], &x)? {
            return Ok(Value::Bool(false));
        }
    }
    Ok(Value::Bool(true))
}

fn find(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    for x in iter_arg(c, &a, 0)? {
        if holds(it, c, &a[1], &x)? {
            return Ok(x);
        }
    }
    Ok(Value::Nil)
}

/// Stable merge sort with a fallible comparison: `slice::sort_by` may panic on an inconsistent
/// order, which is what incomparable values would produce. Bottom-up over indices, so elements
/// are moved once instead of cloned at every level.
fn merge_sort<T>(
    v: Vec<T>,
    cmp: &mut impl FnMut(&T, &T) -> Result<Ordering, Flow>,
) -> Result<Vec<T>, Flow> {
    let n = v.len();
    let mut idx: Vec<usize> = (0..n).collect();
    let mut buf = vec![0; n];
    let mut width = 1;
    while width < n {
        for lo in (0..n).step_by(2 * width) {
            let mid = (lo + width).min(n);
            let hi = (lo + 2 * width).min(n);
            let (mut i, mut j) = (lo, mid);
            for slot in &mut buf[lo..hi] {
                // Take from the right only when the left is strictly greater: equal elements keep
                // their order. Comparing in element order makes errors name the types in that order.
                let right =
                    j < hi && (i == mid || cmp(&v[idx[i]], &v[idx[j]])? == Ordering::Greater);
                if right {
                    *slot = idx[j];
                    j += 1;
                } else {
                    *slot = idx[i];
                    i += 1;
                }
            }
        }
        std::mem::swap(&mut idx, &mut buf);
        width *= 2;
    }
    let mut items: Vec<Option<T>> = v.into_iter().map(Some).collect();
    Ok(idx.into_iter().map(|i| items[i].take().unwrap()).collect())
}

/// Without a key function a dict is ordered by key alone: the pairs would compare the same
/// (keys are unique) but an error would name lists instead of the keys' types.
fn sort(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let f = optional_fn(c, &a, 1)?;
    let is_dict = matches!(a[0], Value::Dict(_));
    let mut keyed = Vec::new();
    for x in finite_arg(c, &a, 0)? {
        let key = match (f, &x) {
            (Some(f), _) => it.call_cb(f, vec![x.clone()], c)?,
            (None, p) if is_dict && p.is_list() => p.as_list().unwrap()[0].clone(),
            (None, _) => x.clone(),
        };
        keyed.push((key, x));
    }
    let sorted = merge_sort(keyed, &mut |x, y| {
        x.0.compare(&y.0).ok_or_else(|| incomparable(c, &x.0, &y.0))
    })?;
    Ok(rebuilt(&a[0], sorted.into_iter().map(|(_, x)| x).collect()))
}

fn rev(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    match &a[0] {
        Value::Range(r) => r
            .rev()
            .map(|r| Value::Range(Rc::new(r)))
            .ok_or_else(|| c.err("an unbounded range has no last element to start from")),
        Value::Str(s) => Ok(Value::str(s.chars().rev().collect::<String>())),
        _ => {
            let mut v: Vec<Value> = finite_arg(c, &a, 0)?.collect();
            v.reverse();
            Ok(rebuilt(&a[0], v))
        }
    }
}

fn rot(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let k = |len: usize| -> Result<usize, Flow> {
        let k = int_arg(c, &a, 1)?;
        // rem_euclid maps a negative k to the equivalent left rotation.
        Ok(k.rem_euclid(len.max(1) as i64) as usize)
    };
    match &a[0] {
        Value::Str(s) => {
            let mut v: Vec<char> = s.chars().collect();
            let n = k(v.len())?;
            v.rotate_left(n);
            Ok(Value::str(v.into_iter().collect::<String>()))
        }
        l if l.is_list() => {
            let mut v: Vec<Value> = l.as_list().unwrap().to_vec();
            let n = k(v.len())?;
            v.rotate_left(n);
            Ok(Value::list(v))
        }
        v => Err(c.arg_err(0, "a list or str", v)),
    }
}

/// A negative count of `take`/`drop` counts from the end, so the sequence must be finite.
fn from_end_check(c: &Ctx, a: &[Value]) -> Result<(), Flow> {
    match &a[0] {
        Value::Range(r) if r.end.is_none() => Err(Diag::new(
            format!("`{}`: a negative count needs a finite sequence", c.name),
            c.site,
        )
        .hint("an unbounded range has no end to count back from; use a bounded range or a positive count")
        .into()),
        _ => Ok(()),
    }
}

fn take(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let n = int_arg(c, &a, 1)?;
    if n >= 0 {
        return Ok(rebuilt(
            &a[0],
            iter_arg(c, &a, 0)?.take(n as usize).collect(),
        ));
    }
    from_end_check(c, &a)?;
    let xs: Vec<Value> = finite_arg(c, &a, 0)?.collect();
    let keep = xs.len().saturating_sub(n.unsigned_abs() as usize);
    Ok(rebuilt(&a[0], xs[keep..].to_vec()))
}

fn rep(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let n = int_arg(c, &a, 1)?;
    if n < 0 {
        return Err(c.arg_err(1, "a non-negative count", &a[1]));
    }
    Ok(Value::list(vec![a[0].clone(); n as usize]))
}

fn drop(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let n = int_arg(c, &a, 1)?;
    match &a[0] {
        Value::Range(r) if n >= 0 => Ok(Value::Range(Rc::new(r.sub(n as u64, None)))),
        Value::Range(r) => {
            from_end_check(c, &a)?;
            let len = r.len().unwrap_or(0);
            let kept = len.saturating_sub(n.unsigned_abs());
            Ok(Value::Range(Rc::new(r.sub(0, Some(kept)))))
        }
        _ if n >= 0 => Ok(rebuilt(
            &a[0],
            finite_arg(c, &a, 0)?.skip(n as usize).collect(),
        )),
        _ => {
            let xs: Vec<Value> = finite_arg(c, &a, 0)?.collect();
            let kept = xs.len().saturating_sub(n.unsigned_abs() as usize);
            Ok(rebuilt(&a[0], xs[..kept].to_vec()))
        }
    }
}

fn len(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    match a[0].count() {
        Some(n) => Ok(Value::Int(n as i64)),
        None if matches!(a[0], Value::Range(_)) => Err(c.arg_err(0, "a bounded range", &a[0])),
        None => Err(c.arg_err(0, "a list, range, set, dict or str", &a[0])),
    }
}

fn enumerate(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    Ok(Value::list(
        finite_arg(c, &a, 0)?
            .enumerate()
            .map(|(i, x)| Value::list(vec![Value::Int(i as i64), x]))
            .collect(),
    ))
}

fn zip(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let unbounded = |v: &Value| matches!(v, Value::Range(r) if r.end.is_none());
    if unbounded(&a[0]) && unbounded(&a[1]) {
        return Err(c.err("both sequences are unbounded, so the result would never end"));
    }
    let (xs, ys) = (iter_arg(c, &a, 0)?, iter_arg(c, &a, 1)?);
    Ok(Value::list(
        xs.zip(ys).map(|(x, y)| Value::list(vec![x, y])).collect(),
    ))
}

fn step(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let n = int_arg(c, &a, 1)?;
    if n < 1 {
        return Err(c.arg_err(1, "a positive step", &a[1]));
    }
    match &a[0] {
        Value::Range(r) => {
            let step = r
                .step
                .checked_mul(n)
                .ok_or_else(|| c.err("step is too large"))?;
            Ok(Value::Range(Rc::new(RangeVal {
                step,
                ..(**r).clone()
            })))
        }
        _ => Ok(Value::list(
            finite_arg(c, &a, 0)?.step_by(n as usize).collect(),
        )),
    }
}

/// Rows must be all lists or all strings; the result has the same row kind.
fn transpose(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let bad = || c.arg_err(0, "a list of lists or a list of strings", &a[0]);
    let rows: Vec<Value> = finite_arg(c, &a, 0)?.collect();
    let strs = matches!(rows.first(), Some(Value::Str(_)));
    let mut cols: Vec<Vec<Value>> = Vec::new();
    let mut width = None;
    for (i, row) in rows.iter().enumerate() {
        let cells: Vec<Value> = match (row, strs) {
            (Value::Str(_), true) => row.iter().unwrap().collect(),
            (r, false) if r.is_list() => row.iter().unwrap().collect(),
            _ => return Err(bad()),
        };
        match width {
            None => {
                width = Some(cells.len());
                cols = vec![Vec::with_capacity(rows.len()); cells.len()];
            }
            Some(w) if w != cells.len() => {
                return Err(Diag::new(
                    format!("`transpose` needs rows of equal length, but row {i} has {} and row 0 has {w}", cells.len()),
                    c.arg_span(0),
                )
                .primary_text(a[0].describe())
                .hint("pad the short rows first, or use `zip` to stop at the shortest")
                .into());
            }
            Some(_) => {}
        }
        for (col, cell) in cols.iter_mut().zip(cells) {
            col.push(cell);
        }
    }
    Ok(Value::list(
        cols.into_iter()
            .map(|col| {
                if strs {
                    Value::str(col.iter().map(|v| v.display()).collect::<String>())
                } else {
                    Value::list(col)
                }
            })
            .collect(),
    ))
}

fn size_arg(c: &Ctx, a: &[Value]) -> Result<usize, Flow> {
    let n = int_arg(c, a, 1)?;
    usize::try_from(n)
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| c.arg_err(1, "a positive size", &a[1]))
}

/// Pieces of a sequence: strings give strings, everything else lists.
fn piece(src: &Value, items: &[Value]) -> Value {
    match src {
        Value::Str(_) => Value::str(items.iter().map(|v| v.display()).collect::<String>()),
        _ => Value::list(items.to_vec()),
    }
}

fn windows(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let n = size_arg(c, &a)?;
    let xs: Vec<Value> = finite_arg(c, &a, 0)?.collect();
    Ok(Value::list(
        xs.windows(n).map(|w| piece(&a[0], w)).collect(),
    ))
}

fn chunks(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let n = size_arg(c, &a)?;
    let mut xs: Vec<Value> = finite_arg(c, &a, 0)?.collect();
    if c.argc == 3 && xs.len() % n != 0 {
        let len = xs.len().next_multiple_of(n);
        xs.resize(len, a[2].clone());
    }
    Ok(Value::list(xs.chunks(n).map(|w| piece(&a[0], w)).collect()))
}

/// The first match: element index in a list (or other sequence), character index of a substring
/// in a str, key whose value is `x` in a dict.
fn idx(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let x = &a[1];
    let found = match &a[0] {
        Value::Dict(d) => {
            return Ok(d
                .map
                .iter()
                .find(|(_, v)| *v == x)
                .map(|(k, _)| k.clone())
                .unwrap_or(Value::Nil));
        }
        Value::Str(s) => match x {
            Value::Str(sub) => s.find(&**sub).map(|byte| s[..byte].chars().count()),
            _ => return Err(c.arg_err(1, "a str to look for in a str", x)),
        },
        _ => finite_arg(c, &a, 0)?.position(|v| v == *x),
    };
    Ok(found.map_or(Value::Nil, |i| Value::Int(i as i64)))
}

/// The out-of-range error shared by `del` and `ins`, worded like the indexing error.
fn index_err(c: &Ctx, n: i64, len: usize, hint: &str) -> Flow {
    Diag::new(
        format!("index {n} out of bounds for list of length {len}"),
        c.arg_span(1),
    )
    .primary_text(format!("index {n}"))
    .hint(hint)
    .into()
}

/// Copy-on-write: mutates in place when the list is not shared.
fn del(_: &mut Interp, c: &Ctx, mut a: Vec<Value>) -> R {
    let k = a.pop().expect("arity 2");
    match a.pop().expect("arity 2") {
        mut l if l.is_list() => {
            let Value::Int(i) = k else {
                return Err(c.arg_err(1, "an integer index", &k));
            };
            let len = l.count().unwrap_or(0);
            let at = ops::resolve_index(i, len).ok_or_else(|| {
                index_err(
                    c,
                    i,
                    len,
                    "negative indices count from the end: `-1` is the last element",
                )
            })?;
            l.make_list_mut().unwrap().remove(at);
            Ok(l)
        }
        Value::Dict(mut d) => {
            if d.map.contains_key(&k) {
                Rc::make_mut(&mut d).map.shift_remove(&k);
            }
            Ok(Value::Dict(d))
        }
        Value::Set(mut s) => {
            if s.contains(&k) {
                Rc::make_mut(&mut s).shift_remove(&k);
            }
            Ok(Value::Set(s))
        }
        v => Err(c.arg_err(0, "a list, dict or set", &v)),
    }
}

fn ins(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let i = int_arg(c, &a, 1)?;
    let Some(l) = a[0].as_list() else {
        return Err(c.arg_err(0, "a list", &a[0]));
    };
    let len = l.len();
    // Same shift as indexing, but `len` is a valid position (append).
    let at = if i < 0 { i + len as i64 } else { i };
    if at < 0 || at > len as i64 {
        return Err(index_err(
            c,
            i,
            len,
            "valid positions run from `-len` to `len`; `len` appends",
        ));
    }
    let mut out = l.to_vec();
    out.insert(at as usize, a[2].clone());
    Ok(Value::list(out))
}
