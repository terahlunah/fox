//! `ortho ring`

use super::{Builtin, Ctx};
use crate::{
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
];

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
    let Value::List(l) = &a[0] else {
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

fn shifted(c: &Ctx, p: &[i64], offsets: impl Iterator<Item = Vec<i64>>) -> R {
    let mut out = Vec::new();
    for d in offsets {
        let q: Option<Vec<Value>> = p
            .iter()
            .zip(&d)
            .map(|(x, dx)| x.checked_add(*dx).map(Value::Int))
            .collect();
        out.push(Value::list(q.ok_or_else(|| c.err("integer overflow"))?));
    }
    Ok(Value::list(out))
}

/// 2D: clockwise from up. Other dimensions: per axis in order, `-1` then `+1`.
fn ortho(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let p = point_arg(c, &a)?;
    let n = p.len();
    if n == 2 {
        return shifted(c, &p, ORTHO_2D.iter().map(|d| d.to_vec()));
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
        return shifted(c, &p, RING_2D.iter().map(|d| d.to_vec()));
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
