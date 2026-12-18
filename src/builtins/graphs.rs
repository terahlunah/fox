//! `bfs dijkstra`

use std::{
    cmp::{Ordering, Reverse},
    collections::{BinaryHeap, VecDeque},
    rc::Rc,
};

use super::{Builtin, Ctx};
use crate::{
    ast::BinOp,
    diag::Diag,
    eval::{Flow, Interp, R},
    ops,
    value::{Dict, VMap, ValIter, Value},
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "bfs",
        params: "start, next",
        arity: 2,
        lift: false,
        sig: r#"bfs(start: any | set, next: dict | node → iter) → dict[any, num]"#,
        doc: r#"Breadth-first search. `next(node)` returns an iterable of neighbors. Gives a dict from every reachable node to its distance in steps, in discovery order (`start` first, at 0). A set `start` holds several sources, all at 0, so distances are to the nearest one. A dict `next` maps nodes to their neighbors; a node it lacks has none (or the dict's default)."#,
        example: r#"bfs(0, {n: n < 3 ? [n+1] : []})  # [0: 0, 1: 1, 2: 2, 3: 3]"#,
        f: bfs,
    },
    Builtin {
        name: "dijkstra",
        params: "start, next",
        arity: 2,
        lift: false,
        sig: r#"dijkstra(start: any | set, next: dict | node → iter[[any, num]]) → dict[any, num]"#,
        doc: r#"Shortest paths. `next(node)` returns an iterable of `[node, cost]` pairs with costs of at least 0. Gives a dict from every reachable node to its minimal cost, in settling order; unreachable nodes are absent. A set `start` holds several sources, all at cost 0. A dict `next` maps nodes to their pairs, as for `bfs`."#,
        example: r#"dijkstra(0, {n: n < 2 ? [[n+1, 2]] : []})  # [0: 0, 1: 2, 2: 4]"#,
        f: dijkstra,
    },
];

fn dict(map: VMap<Value>) -> Value {
    Value::Dict(Rc::new(Dict { map, default: None }))
}

/// Error at the `next` argument, since that is the function that returned something unusable.
fn next_err(c: &Ctx, expected: &str, found: String, hint: &str) -> Flow {
    Diag::new(
        format!("`{}`: `next` must return {expected}", c.name),
        c.arg_span(1),
    )
    .primary_text(found)
    .hint(hint)
    .into()
}

/// The elements of a `next` result. Unbounded ranges are rejected: they would never finish.
fn neighbors(
    c: &Ctx,
    node: &Value,
    r: &Value,
    expected: &str,
    hint: &str,
) -> Result<ValIter, Flow> {
    match r {
        Value::Range(rg) if rg.end.is_none() => None,
        _ => r.iter(),
    }
    .ok_or_else(|| {
        let found = format!("returned {} for node {}", r.describe(), node.preview());
        next_err(c, expected, found, hint)
    })
}

/// The `next` argument: a function, or a dict of adjacency lists read as `{d[$]}`.
enum Next<'a> {
    Func(&'a Value),
    Dict(&'a Dict),
}

impl<'a> Next<'a> {
    fn arg(c: &Ctx, a: &'a [Value]) -> Result<Self, Flow> {
        match &a[1] {
            f @ Value::Func(_) => Ok(Next::Func(f)),
            Value::Dict(d) => Ok(Next::Dict(d)),
            v => Err(c.arg_err(1, "a function or dict", v)),
        }
    }

    /// A node missing from a dict has no neighbors (or the dict's default), so sinks need no entry.
    fn call(&self, it: &mut Interp, c: &Ctx, node: &Value) -> R {
        match self {
            Next::Func(f) => it.call_cb(f, vec![node.clone()], c),
            Next::Dict(d) => Ok(d
                .map
                .get(node)
                .or(d.default.as_ref())
                .cloned()
                .unwrap_or_else(|| Value::list(vec![]))),
        }
    }
}

/// The source nodes: a set's elements, or `start` itself. A set is never a single node, since
/// nodes that are lists (points, `[pos, dir]` states) are the common case.
fn sources(start: &Value) -> Vec<Value> {
    match start {
        Value::Set(s) => s.iter().cloned().collect(),
        _ => vec![start.clone()],
    }
}

/// Distance in steps from `start` to every reachable node, in discovery order.
fn bfs(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let next = Next::arg(c, &a)?;
    let mut dist: VMap<Value> = Default::default();
    let mut queue = VecDeque::new();
    for s in sources(&a[0]) {
        dist.insert(s.clone(), Value::Int(0));
        queue.push_back((s, 0i64));
    }
    while let Some((node, d)) = queue.pop_front() {
        let r = next.call(it, c, &node)?;
        let ns = neighbors(
            c,
            &node,
            &r,
            "a list of neighbor nodes",
            "return the neighbors as a list, e.g. `{p: p.ortho}`; an empty list ends the search at that node",
        )?;
        for n in ns {
            if !dist.contains_key(&n) {
                dist.insert(n.clone(), Value::Int(d + 1));
                queue.push_back((n, d + 1));
            }
        }
    }
    Ok(dict(dist))
}

/// Heap entry ordered by cost, then by arrival, so nodes themselves never need an order.
/// Costs are checked comparable (no NaN) before they are pushed.
struct Entry {
    cost: Value,
    seq: u64,
    node: Value,
}

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Entry {}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.cost
            .compare(&other.cost)
            .unwrap_or(Ordering::Equal)
            .then(self.seq.cmp(&other.seq))
    }
}

/// Minimal total cost from `start` to every reachable node, in the order they are settled.
fn dijkstra(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let next = Next::arg(c, &a)?;
    let mut settled: VMap<Value> = Default::default();
    let mut best: VMap<Value> = Default::default();
    let mut heap = BinaryHeap::new();
    let mut seq = 0u64;
    for s in sources(&a[0]) {
        best.insert(s.clone(), Value::Int(0));
        seq += 1;
        heap.push(Reverse(Entry {
            cost: Value::Int(0),
            seq,
            node: s,
        }));
    }
    while let Some(Reverse(Entry { cost, node, .. })) = heap.pop() {
        // A cheaper entry for this node was settled earlier; this one is stale.
        if settled.contains_key(&node) {
            continue;
        }
        settled.insert(node.clone(), cost.clone());
        let r = next.call(it, c, &node)?;
        let pairs = neighbors(
            c,
            &node,
            &r,
            "a list of `[node, cost]` pairs",
            "return pairs such as `{p: p.ortho.map({q: [q, 1]})}`",
        )?;
        for edge in pairs {
            let (to, w) = match edge.as_list() {
                Some(l) if l.len() == 2 => (l[0].clone(), l[1].clone()),
                _ => {
                    return Err(next_err(
                        c,
                        "`[node, cost]` pairs",
                        format!(
                            "returned the item {} for node {}",
                            edge.describe(),
                            node.preview()
                        ),
                        "each neighbor is a 2-element list: the node, then the cost of the step to it",
                    ));
                }
            };
            check_cost(c, &node, &to, &w)?;
            if settled.contains_key(&to) {
                continue;
            }
            let total = ops::binary(BinOp::Add, &cost, &w).map_err(|e| c.op_err(BinOp::Add, e))?;
            if best
                .get(&to)
                .is_none_or(|b| total.compare(b) == Some(Ordering::Less))
            {
                best.insert(to.clone(), total.clone());
                seq += 1;
                heap.push(Reverse(Entry {
                    cost: total,
                    seq,
                    node: to,
                }));
            }
        }
    }
    Ok(dict(settled))
}

/// Costs must be non-negative numbers; Dijkstra's settled distances are wrong otherwise.
fn check_cost(c: &Ctx, from: &Value, to: &Value, w: &Value) -> Result<(), Flow> {
    // Built only on failure: this runs for every edge.
    let edge = || format!("the edge {} -> {}", from.preview(), to.preview());
    let bad = |msg: String, hint: &str| -> Flow {
        Diag::new(msg, c.arg_span(1))
            .primary_text(format!("cost {} on {}", w.describe(), edge()))
            .hint(hint)
            .into()
    };
    if !matches!(w, Value::Int(_) | Value::Big(_) | Value::Float(_)) {
        return Err(bad(
            format!(
                "`dijkstra`: edge cost must be a number, found {}",
                w.type_name()
            ),
            "each neighbor is `[node, cost]` with a numeric cost",
        ));
    }
    match w.compare(&Value::Int(0)) {
        Some(Ordering::Less) => Err(bad(
            format!("`dijkstra`: negative cost on {}", edge()),
            "Dijkstra needs costs of at least 0",
        )),
        None => Err(bad(
            format!("`dijkstra`: edge cost must not be NaN, on {}", edge()),
            "check the arithmetic that produced the cost",
        )),
        _ => Ok(()),
    }
}
