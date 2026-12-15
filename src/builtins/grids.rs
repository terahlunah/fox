//! `ortho ring dims cells plot`

use super::{Builtin, Ctx, finite_arg};
use crate::{
    diag::Diag,
    eval::{Flow, Interp, R},
    value::Value,
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "ortho",
        params: "p",
        arity: 1,
        lift: false,
        sig: r#"ortho(p: list[num]) → list[list[num]]"#,
        doc: r#"The 2N orthogonal neighbors of an N-dimensional integer point. In 2D (y grows downward) the order is clockwise from up: up, right, down, left. Other dimensions go per axis, `-1` then `+1`."#,
        example: r#"[0, 0].ortho  # [[0, -1], [1, 0], [0, 1], [-1, 0]]"#,
        f: ortho,
    },
    Builtin {
        name: "ring",
        params: "p",
        arity: 1,
        lift: false,
        sig: r#"ring(p: list[num]) → list[list[num]]"#,
        doc: r#"All 3^N-1 neighbors of an N-dimensional integer point. In 2D the order is clockwise from up (up, up-right, right, ...). Other dimensions list the offsets in lexicographic order (`-1 < 0 < 1`)."#,
        example: r#"[0, 0].ring.len  # 8"#,
        f: ring,
    },
    Builtin {
        name: "dims",
        params: "points",
        arity: 1,
        lift: false,
        sig: r#"dims(points: list[[num, num]] | set[[num, num]] | dict[[num, num], any]) → list[num]"#,
        doc: r#"The size `[w, h]` of the bounding box of the points, as `plot` draws it; `$$.grid.dims` is the input's width and height. No points give `[0, 0]`."#,
        example: r#""abc\ndef".grid.dims  # [3, 2]"#,
        f: dims,
    },
    Builtin {
        name: "cells",
        params: "size",
        arity: 1,
        lift: false,
        sig: r#"cells(size: list[num]) → list[list[num]]"#,
        doc: r#"Every point `[x, y]` of a `[w, h]` box from `[0, 0]`, row by row like `grid`'s keys. A grid of `.` is `[w, h].cells.map({[$, "."]}).dict`."#,
        example: r#"[2, 2].cells  # [[0, 0], [1, 0], [0, 1], [1, 1]]"#,
        f: cells,
    },
    Builtin {
        name: "plot",
        params: "points, full?, empty?",
        arity: 3,
        lift: false,
        sig: r#"plot(points: list[[num, num]] | set[[num, num]] | dict[[num, num], any], full?: str, empty?: str) → str"#,
        doc: r##"Draws the bounding box of the points, one line per row, joined by `\n` (no trailing newline); same coordinates as `grid` (x the column, y the row, down). A list or set of integer `[x, y]` points draws `full` (default `"#"`) at each and `empty` (default `"."`) elsewhere. A dict `[x, y]: v` draws its values instead (strs raw, others as literals) and ignores `full`, so `$$.grid.plot` gives a rectangular input back. No points give `""`."##,
        example: r##"[[0, 0], [2, 1]].plot  # "#..\n..#""##,
        f: plot,
    },
];

/// Most cells a plot or `cells` may cover, so a huge box fails instead of exhausting memory.
const MAX_CELLS: i128 = 1 << 25;

/// 2D neighbors clockwise from up, in screen coordinates (`y` grows downward).
const ORTHO_2D: [[i64; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];
const RING_2D: [[i64; 2]; 8] = [
    [0, -1],
    [1, -1],
    [1, 0],
    [1, 1],
    [0, 1],
    [-1, 1],
    [-1, 0],
    [-1, -1],
];

fn point_arg(c: &Ctx, a: &[Value]) -> Result<Vec<i64>, Flow> {
    let Some(l) = a[0].as_list() else {
        return Err(c.arg_err(0, "a list of integers", &a[0]));
    };
    l.iter()
        .map(|v| match v {
            Value::Int(n) => Ok(*n),
            Value::Big(_) => Err(c.arg_err(0, "a list of integers that fit in 64 bits", &a[0])),
            _ => Err(c.arg_err(0, "a list of integers", &a[0])),
        })
        .collect()
}

fn shifted(c: &Ctx, p: &[i64], offsets: impl Iterator<Item = impl AsRef<[i64]>>) -> R {
    let mut out = Vec::new();
    let mut q = Vec::with_capacity(p.len());
    for d in offsets {
        q.clear();
        for (x, dx) in p.iter().zip(d.as_ref()) {
            q.push(
                x.checked_add(*dx)
                    .ok_or_else(|| c.err("integer overflow"))?,
            );
        }
        out.push(Value::from_ints(&q));
    }
    Ok(Value::list(out))
}

/// 2D: clockwise from up. Other dimensions: per axis in order, `-1` then `+1`.
fn ortho(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let p = point_arg(c, &a)?;
    let n = p.len();
    if n == 2 {
        return shifted(c, &p, ORTHO_2D.iter());
    }
    let offsets = (0..n).flat_map(|axis| {
        [-1, 1].map(|s| {
            let mut d = vec![0; n];
            d[axis] = s;
            d
        })
    });
    shifted(c, &p, offsets)
}

/// 2D: clockwise from up. Other dimensions: offsets in lexicographic order (`-1 < 0 < 1`, first
/// coordinate varying slowest).
fn ring(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let p = point_arg(c, &a)?;
    let n = p.len();
    if n == 2 {
        return shifted(c, &p, RING_2D.iter());
    }
    let n_u32 = u32::try_from(n).map_err(|_| c.err("too many dimensions"))?;
    let total = 3usize
        .checked_pow(n_u32)
        .filter(|t| *t <= 1 << 24)
        .ok_or_else(|| c.err(format!("{n} dimensions give too many neighbors")))?;
    let offsets = (0..total).filter(|&i| i != total / 2).map(|i| {
        // Base-3 digits, most significant first; digit 0, 1, 2 means offset -1, 0, +1.
        let mut d = vec![0i64; n];
        let mut rest = i;
        for slot in d.iter_mut().rev() {
            *slot = (rest % 3) as i64 - 1;
            rest /= 3;
        }
        d
    });
    shifted(c, &p, offsets)
}

/// An `[x, y]` point with its dict value, if it came from a dict.
type Cell = ([i64; 2], Option<Value>);

/// The `[x, y]` points of argument 0 (a dict's keys).
fn points_arg(c: &Ctx, a: &[Value]) -> Result<Vec<Cell>, Flow> {
    let dict = matches!(&a[0], Value::Dict(_));
    let mut cells = Vec::new();
    for (i, x) in finite_arg(c, a, 0)?.enumerate() {
        // A dict yields `[k, v]` pairs; its point is the key.
        let kv = x.as_list().filter(|_| dict);
        let (p, v) = match &kv {
            Some(kv) => (&kv[0], Some(kv[1].clone())),
            None => (&x, None),
        };
        if let Some(xy) = p.as_list()
            && let [Value::Int(px), Value::Int(py)] = xy[..]
        {
            cells.push(([px, py], v));
            continue;
        }
        return Err(Diag::new(
            format!(
                "`{}` expects `[x, y]` integer points, found {}",
                c.name,
                p.type_name()
            ),
            c.arg_span(0),
        )
        .primary_text(format!("element {i} is {}", p.describe()))
        .hint("a list or set of points, or a dict keyed by points like `grid`'s")
        .into());
    }
    Ok(cells)
}

/// Lowest and highest corner of the points' bounding box.
fn bounds<'a>(points: impl IntoIterator<Item = &'a [i64; 2]>) -> Option<([i64; 2], [i64; 2])> {
    points.into_iter().fold(None, |acc, p| {
        let (mut lo, mut hi) = acc.unwrap_or((*p, *p));
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
        Some((lo, hi))
    })
}

fn dims(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let points = points_arg(c, &a)?;
    let size = bounds(points.iter().map(|(p, _)| p)).map_or([0, 0], |(lo, hi)| {
        [0, 1].map(|k| i128::from(hi[k]) - i128::from(lo[k]) + 1)
    });
    Ok(Value::list(
        size.iter()
            .map(|&n| i64::try_from(n).map_or_else(|_| Value::big(n.into()), Value::Int))
            .collect(),
    ))
}

fn cells(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let expected = "a size `[w, h]` of integers of at least 0";
    let Some(l) = a[0].as_list() else {
        return Err(c.arg_err(0, expected, &a[0]));
    };
    let [Value::Int(w), Value::Int(h)] = l[..] else {
        return Err(c.arg_err(0, expected, &a[0]));
    };
    if w < 0 || h < 0 {
        return Err(c.arg_err(0, expected, &a[0]));
    }
    if i128::from(w) * i128::from(h) > MAX_CELLS {
        return Err(c.err(format!("a {w} x {h} box has too many cells")));
    }
    Ok(Value::list(
        (0..h)
            .flat_map(|y| (0..w).map(move |x| Value::list(vec![Value::Int(x), Value::Int(y)])))
            .collect(),
    ))
}

fn plot(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let text = |i: usize, default: &str| match &a[i] {
        Value::Nil => Ok(default.to_string()),
        Value::Str(s) => Ok(s.to_string()),
        v => Err(c.arg_err(i, "a str", v)),
    };
    let (full, empty) = (text(1, "#")?, text(2, ".")?);
    let cells = points_arg(c, &a)?;
    let Some((lo, hi)) = bounds(cells.iter().map(|(p, _)| p)) else {
        return Ok(Value::str(""));
    };
    let (w, h) = (
        hi[0] as i128 - lo[0] as i128 + 1,
        hi[1] as i128 - lo[1] as i128 + 1,
    );
    if w * h > MAX_CELLS {
        return Err(c.err(format!("the points span {w} x {h} cells, too many to draw")));
    }
    let mut drawn: Vec<Option<String>> = vec![None; (w * h) as usize];
    for (p, v) in cells {
        let at = (p[1] - lo[1]) as usize * w as usize + (p[0] - lo[0]) as usize;
        drawn[at] = Some(v.map_or_else(|| full.clone(), |v| v.display()));
    }
    let mut out = String::new();
    for (i, cell) in drawn.iter().enumerate() {
        if i > 0 && i % w as usize == 0 {
            out.push('\n');
        }
        out.push_str(cell.as_deref().unwrap_or(&empty));
    }
    Ok(Value::str(out))
}
