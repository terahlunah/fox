//! `abs sign gcd lcm sqrt floor ceil round`

use super::{Builtin, Ctx, int_arg};
use crate::{
    eval::{Flow, Interp, R},
    value::Value,
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "abs",
        params: "x",
        arity: 1,
        f: abs,
    },
    Builtin {
        name: "sign",
        params: "x",
        arity: 1,
        f: sign,
    },
    Builtin {
        name: "gcd",
        params: "a, b",
        arity: 2,
        f: gcd,
    },
    Builtin {
        name: "lcm",
        params: "a, b",
        arity: 2,
        f: lcm,
    },
    Builtin {
        name: "sqrt",
        params: "x",
        arity: 1,
        f: sqrt,
    },
    Builtin {
        name: "floor",
        params: "x",
        arity: 1,
        f: floor,
    },
    Builtin {
        name: "ceil",
        params: "x",
        arity: 1,
        f: ceil,
    },
    Builtin {
        name: "round",
        params: "x",
        arity: 1,
        f: round,
    },
];

fn overflow(c: &Ctx) -> Flow {
    c.err("integer overflow")
}

fn abs(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    match &a[0] {
        Value::Int(n) => n.checked_abs().map(Value::Int).ok_or_else(|| overflow(c)),
        Value::Float(f) => Ok(Value::Float(f.abs())),
        v => Err(c.arg_err(0, "a num", v)),
    }
}

fn sign(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    match &a[0] {
        Value::Int(n) => Ok(Value::Int(n.signum())),
        Value::Float(f) if f.is_nan() => Err(c.arg_err(0, "a number, not NaN", &a[0])),
        Value::Float(f) => Ok(Value::Int(if *f > 0.0 {
            1
        } else if *f < 0.0 {
            -1
        } else {
            0
        })),
        v => Err(c.arg_err(0, "a num", v)),
    }
}

/// Euclid on `u64` magnitudes, so `i64::MIN` needs no special case.
fn gcd_u(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn gcd(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let (x, y) = (int_arg(c, &a, 0)?, int_arg(c, &a, 1)?);
    i64::try_from(gcd_u(x.unsigned_abs(), y.unsigned_abs()))
        .map(Value::Int)
        .map_err(|_| overflow(c))
}

fn lcm(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let (x, y) = (int_arg(c, &a, 0)?, int_arg(c, &a, 1)?);
    if x == 0 || y == 0 {
        return Ok(Value::Int(0));
    }
    let (ux, uy) = (x.unsigned_abs(), y.unsigned_abs());
    (ux / gcd_u(ux, uy))
        .checked_mul(uy)
        .and_then(|n| i64::try_from(n).ok())
        .map(Value::Int)
        .ok_or_else(|| overflow(c))
}

fn float_arg(c: &Ctx, a: &[Value]) -> Result<f64, Flow> {
    match &a[0] {
        Value::Int(n) => Ok(*n as f64),
        Value::Float(f) => Ok(*f),
        v => Err(c.arg_err(0, "a num", v)),
    }
}

fn sqrt(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let x = float_arg(c, &a)?;
    if x < 0.0 {
        return Err(c.arg_err(0, "a non-negative number", &a[0]));
    }
    Ok(Value::Float(x.sqrt()))
}

/// 2^63 is exactly representable, so the range check against it is precise.
const TWO_63: f64 = 9_223_372_036_854_775_808.0;

/// Integers pass through; floats are rounded by `f` and must land in the `i64` range.
fn to_int(c: &Ctx, a: &[Value], f: fn(f64) -> f64) -> R {
    match &a[0] {
        Value::Int(_) => Ok(a[0].clone()),
        Value::Float(x) => {
            let r = f(*x);
            if r.is_finite() && (-TWO_63..TWO_63).contains(&r) {
                Ok(Value::Int(r as i64))
            } else {
                Err(c.arg_err(0, "a finite number that fits an integer", &a[0]))
            }
        }
        v => Err(c.arg_err(0, "a num", v)),
    }
}

fn floor(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    to_int(c, &a, f64::floor)
}

fn ceil(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    to_int(c, &a, f64::ceil)
}

/// Halves round away from zero.
fn round(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    to_int(c, &a, f64::round)
}
