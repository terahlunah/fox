//! `abs sign gcd lcm pow sqrt floor ceil round`

use num_bigint::{BigInt, Sign};
use num_integer::Integer;
use num_traits::{FromPrimitive, Signed, ToPrimitive};

use super::{Builtin, Ctx};
use crate::{
    eval::{Flow, Interp, R},
    value::Value,
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "abs",
        params: "x",
        arity: 1,
        lift: true,
        sig: r#"abs(x: num) → num"#,
        doc: r#"Absolute value."#,
        example: r#"(-3).abs  # 3"#,
        f: abs,
    },
    Builtin {
        name: "sign",
        params: "x",
        arity: 1,
        lift: true,
        sig: r#"sign(x: num) → num"#,
        doc: r#"`-1`, `0` or `1`, an integer."#,
        example: r#"(-7).sign  # -1"#,
        f: sign,
    },
    Builtin {
        name: "gcd",
        params: "a, b",
        arity: 2,
        lift: false,
        sig: r#"gcd(a: num, b: num) → num"#,
        doc: r#"Greatest common divisor of two integers, never negative. `reduce(gcd)` folds a list."#,
        example: r#"gcd(12, 18)  # 6"#,
        f: gcd,
    },
    Builtin {
        name: "lcm",
        params: "a, b",
        arity: 2,
        lift: false,
        sig: r#"lcm(a: num, b: num) → num"#,
        doc: r#"Least common multiple of two integers, never negative. `reduce(lcm)` folds a list."#,
        example: r#"lcm(4, 6)  # 12"#,
        f: lcm,
    },
    Builtin {
        name: "pow",
        params: "b, e, m",
        arity: 3,
        lift: false,
        sig: r#"pow(b: num, e: num, m: num) → num"#,
        doc: r#"`b ** e % m` for integers without the huge intermediate: `e >= 0`, `m > 0`, result in `[0, m)`."#,
        example: r#"pow(3, 4, 5)  # 1"#,
        f: pow,
    },
    Builtin {
        name: "sqrt",
        params: "x",
        arity: 1,
        lift: true,
        sig: r#"sqrt(x: num) → num"#,
        doc: r#"Square root, always a float; a negative number is an error."#,
        example: r#"16.sqrt  # 4.0"#,
        f: sqrt,
    },
    Builtin {
        name: "floor",
        params: "x",
        arity: 1,
        lift: true,
        sig: r#"floor(x: num) → num"#,
        doc: r#"Rounds down to an integer (an integer passes through); a float beyond i64 gives a big integer."#,
        example: r#"2.7.floor  # 2"#,
        f: floor,
    },
    Builtin {
        name: "ceil",
        params: "x",
        arity: 1,
        lift: true,
        sig: r#"ceil(x: num) → num"#,
        doc: r#"Rounds up to an integer (an integer passes through)."#,
        example: r#"2.1.ceil  # 3"#,
        f: ceil,
    },
    Builtin {
        name: "round",
        params: "x, digits?",
        arity: 2,
        lift: true,
        sig: r#"round(x: num, digits?: num) → num"#,
        doc: r#"Rounds to an integer, halves away from zero (an integer passes through). With `digits`, rounds a float to that many decimals and stays a float."#,
        example: r#"(2 // 3).round(2)  # 0.67"#,
        f: round,
    },
];

fn abs(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    match &a[0] {
        // Only `i64::MIN` has no i64 magnitude.
        Value::Int(n) => Ok(n
            .checked_abs()
            .map_or_else(|| Value::big(BigInt::from(*n).abs()), Value::Int)),
        Value::Big(b) => Ok(Value::big(b.abs())),
        Value::Float(f) => Ok(Value::Float(f.abs())),
        v => Err(c.arg_err(0, "a num", v)),
    }
}

fn sign(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    match &a[0] {
        Value::Int(n) => Ok(Value::Int(n.signum())),
        Value::Big(b) => Ok(Value::Int(match b.sign() {
            Sign::Minus => -1,
            _ => 1,
        })),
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

/// An integer argument of either representation.
fn big_arg(c: &Ctx, a: &[Value], i: usize) -> Result<BigInt, Flow> {
    a[i].to_bigint()
        .ok_or_else(|| c.arg_err(i, "an integer", &a[i]))
}

fn gcd(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    if let (Value::Int(x), Value::Int(y)) = (&a[0], &a[1]) {
        // The gcd of two i64 magnitudes exceeds i64 only for gcd(MIN, MIN) and gcd(MIN, 0).
        return Ok(
            match i64::try_from(gcd_u(x.unsigned_abs(), y.unsigned_abs())) {
                Ok(n) => Value::Int(n),
                Err(_) => Value::big(BigInt::from(*x).gcd(&BigInt::from(*y))),
            },
        );
    }
    Ok(Value::big(big_arg(c, &a, 0)?.gcd(&big_arg(c, &a, 1)?)))
}

fn lcm(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    if let (Value::Int(x), Value::Int(y)) = (&a[0], &a[1]) {
        if *x == 0 || *y == 0 {
            return Ok(Value::Int(0));
        }
        let (ux, uy) = (x.unsigned_abs(), y.unsigned_abs());
        let small = (ux / gcd_u(ux, uy))
            .checked_mul(uy)
            .and_then(|n| i64::try_from(n).ok());
        if let Some(n) = small {
            return Ok(Value::Int(n));
        }
    }
    Ok(Value::big(big_arg(c, &a, 0)?.lcm(&big_arg(c, &a, 1)?)))
}

/// `pow(b, e, m)`: `b ** e % m` without the huge intermediate.
fn pow(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let (b, e, m) = (big_arg(c, &a, 0)?, big_arg(c, &a, 1)?, big_arg(c, &a, 2)?);
    if e.sign() == Sign::Minus {
        return Err(c.arg_err(1, "a non-negative exponent", &a[1]));
    }
    if m.sign() != Sign::Plus {
        return Err(c.arg_err(2, "a positive modulus", &a[2]));
    }
    if let (Some(b), Some(e), Some(m)) = (b.to_i64(), e.to_u64(), m.to_i64()) {
        return Ok(Value::Int(modpow_i64(b, e, m)));
    }
    // `modpow` rounds like `mod_floor`, so a negative base still lands in `[0, m)`.
    Ok(Value::big(b.modpow(&e, &m)))
}

/// Square-and-multiply in u128, which holds any product of two values below an i64 modulus.
fn modpow_i64(b: i64, mut e: u64, m: i64) -> i64 {
    let m = m as u128;
    let mut base = b.rem_euclid(m as i64) as u128;
    let mut acc = 1 % m;
    while e > 0 {
        if e & 1 == 1 {
            acc = acc * base % m;
        }
        base = base * base % m;
        e >>= 1;
    }
    acc as i64
}

fn float_arg(c: &Ctx, a: &[Value]) -> Result<f64, Flow> {
    a[0].as_f64().ok_or_else(|| c.arg_err(0, "a num", &a[0]))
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

/// Integers pass through; finite floats are rounded by `f`, becoming big integers beyond i64.
fn to_int(c: &Ctx, a: &[Value], f: fn(f64) -> f64) -> R {
    match &a[0] {
        Value::Int(_) | Value::Big(_) => Ok(a[0].clone()),
        Value::Float(x) => {
            let r = f(*x);
            if (-TWO_63..TWO_63).contains(&r) {
                return Ok(Value::Int(r as i64));
            }
            BigInt::from_f64(r)
                .map(Value::big)
                .ok_or_else(|| c.arg_err(0, "a finite number", &a[0]))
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
    let scale = match &a[1] {
        Value::Nil => return to_int(c, &a, f64::round),
        Value::Int(d @ 0..=15) => 10f64.powi(*d as i32),
        d => return Err(c.arg_err(1, "a number of digits from 0 to 15", d)),
    };
    match &a[0] {
        Value::Float(x) => Ok(Value::Float((x * scale).round() / scale)),
        _ => to_int(c, &a, f64::round),
    }
}
