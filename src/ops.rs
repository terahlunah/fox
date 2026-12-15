//! Operators and indexing on values. Errors carry no spans; the evaluator attaches them.

use std::rc::Rc;

use num_bigint::{BigInt, Sign};
use num_integer::Integer;
use num_traits::{ToPrimitive, Zero};

use crate::{
    ast::BinOp,
    value::{Dict, RangeVal, VSet, Value},
};

pub enum OpErr {
    /// Operand types the operator does not support (messages name the innermost types).
    Types {
        ta: &'static str,
        tb: &'static str,
        hint: Option<String>,
    },
    Other(String, Option<String>),
}

/// Bit-size cap on `**` and `<<` results (4 MiB): a typo like `2 ** 10 ** 10` must fail, not
/// exhaust memory.
const MAX_POW_BITS: u64 = 1 << 25;

fn types(op: BinOp, a: &Value, b: &Value) -> OpErr {
    use Value::*;
    let hint = match (op, a, b) {
        (BinOp::Add, l, Str(_)) | (BinOp::Add, Str(_), l) if l.is_list() => {
            Some("`|` concatenates; `+` is element-wise on lists")
        }
        (BinOp::Add, Str(_), Str(_)) => Some("`|` concatenates strings"),
        (BinOp::Add, Str(_), _) | (BinOp::Add, _, Str(_)) => {
            Some("build strings with interpolation (\"{x}\") or `str(x)`; `+` only adds numbers")
        }
        (BinOp::Sub | BinOp::Add, Set(_), Set(_)) => {
            Some("sets use `|` (union), `&`, `^` and `-` (difference)")
        }
        (BinOp::BitOr, l, _) | (BinOp::BitOr, _, l) if l.is_list() => {
            Some("`|` concatenates two lists; wrap a single item as `[x]`")
        }
        (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, ..) => {
            Some("numbers, strings, bools and lists of those can be ordered; other types cannot")
        }
        (BinOp::Mul, Str(_), Float(_)) | (BinOp::Mul, Float(_), Str(_)) => {
            Some("repeat counts must be integers")
        }
        _ => None,
    };
    OpErr::Types {
        ta: a.type_name(),
        tb: b.type_name(),
        hint: hint.map(String::from),
    }
}

fn num_f(v: &Value) -> f64 {
    v.as_f64().expect("caller matched a number")
}

/// Both operands as `BigInt`; only called on integer pairs.
fn big_pair(a: &Value, b: &Value) -> (BigInt, BigInt) {
    (a.to_bigint().unwrap(), b.to_bigint().unwrap())
}

pub fn binary(op: BinOp, a: &Value, b: &Value) -> Result<Value, OpErr> {
    match op {
        BinOp::Add
        | BinOp::Sub
        | BinOp::Mul
        | BinOp::Div
        | BinOp::FDiv
        | BinOp::Rem
        | BinOp::Pow
        | BinOp::Shl
        | BinOp::Shr => arith(op, a, b),
        BinOp::BitOr | BinOp::BitAnd | BinOp::BitXor => bitwise(op, a, b),
        BinOp::Eq => Ok(Value::Bool(a == b)),
        BinOp::Ne => Ok(Value::Bool(a != b)),
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            let Some(o) = a.compare(b) else {
                return Err(types(op, a, b));
            };
            Ok(Value::Bool(match op {
                BinOp::Lt => o.is_lt(),
                BinOp::Le => o.is_le(),
                BinOp::Gt => o.is_gt(),
                _ => o.is_ge(),
            }))
        }
        BinOp::In => contains(a, b).map(Value::Bool),
        BinOp::NotIn => contains(a, b).map(|r| Value::Bool(!r)),
        BinOp::And | BinOp::Or | BinOp::Coalesce => {
            unreachable!("short-circuit operators are evaluated lazily")
        }
    }
}

fn arith(op: BinOp, a: &Value, b: &Value) -> Result<Value, OpErr> {
    use Value::*;
    match (a, b) {
        (Int(x), Int(y)) => int_arith(op, *x, *y),
        (Int(_) | Big(_), Int(_) | Big(_)) => {
            let (x, y) = big_pair(a, b);
            big_arith(op, &x, &y)
        }
        (Int(_) | Big(_) | Float(_), Int(_) | Big(_) | Float(_)) => {
            float_arith(op, num_f(a), num_f(b))
        }
        (Str(s), Int(n)) | (Int(n), Str(s)) if op == BinOp::Mul => {
            let n = usize::try_from(*n).map_err(|_| {
                OpErr::Other(
                    "cannot repeat a string a negative number of times".into(),
                    None,
                )
            })?;
            Ok(Value::str(s.repeat(n)))
        }
        (Point2(x), Point2(y)) => {
            if let Some(p) = point_arith(op, x, y) {
                return Ok(p);
            }
            list_arith(op, a, b)
        }
        (Point3(x), Point3(y)) => {
            if let Some(p) = point_arith(op, x, y) {
                return Ok(p);
            }
            list_arith(op, a, b)
        }
        (Point2(x), Int(n)) | (Int(n), Point2(x)) if scalar_ok(op, a, b) => {
            match point_scalar(op, x, *n, matches!(a, Int(_))) {
                Some(p) => Ok(p),
                None => scalar_arith(op, a, b),
            }
        }
        (Point3(x), Int(n)) | (Int(n), Point3(x)) if scalar_ok(op, a, b) => {
            match point_scalar(op, x, *n, matches!(a, Int(_))) {
                Some(p) => Ok(p),
                None => scalar_arith(op, a, b),
            }
        }
        (l, m) if l.is_list() && m.is_list() => list_arith(op, a, b),
        (l, Int(_) | Big(_) | Float(_)) | (Int(_) | Big(_) | Float(_), l) if l.is_list() => {
            scalar_arith(op, a, b)
        }
        (Set(x), Set(y)) if op == BinOp::Sub => Ok(Set(Rc::new(
            x.iter().filter(|v| !y.contains(*v)).cloned().collect(),
        ))),
        _ => Err(types(op, a, b)),
    }
}

/// Element-wise `+ - *` on equal-length points; `None` when a result leaves i32 or the
/// operator is another one, so the general path decides (big integers, errors).
fn point_arith<const N: usize>(op: BinOp, x: &[i32; N], y: &[i32; N]) -> Option<Value> {
    let f = match op {
        BinOp::Add => i32::checked_add,
        BinOp::Sub => i32::checked_sub,
        BinOp::Mul => i32::checked_mul,
        _ => return None,
    };
    let mut out = [0; N];
    for i in 0..N {
        out[i] = f(x[i], y[i])?;
    }
    Some(Value::from_coords(&out))
}

fn scalar_ok(op: BinOp, _a: &Value, _b: &Value) -> bool {
    matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul)
}

/// Point op scalar (or scalar op point when `scalar_left`), on i32 coordinates.
fn point_scalar<const N: usize>(
    op: BinOp,
    x: &[i32; N],
    n: i64,
    scalar_left: bool,
) -> Option<Value> {
    let n = i32::try_from(n).ok()?;
    let f = match op {
        BinOp::Add => i32::checked_add,
        BinOp::Sub => i32::checked_sub,
        _ => i32::checked_mul,
    };
    let mut out = [0; N];
    for i in 0..N {
        out[i] = if scalar_left {
            f(n, x[i])?
        } else {
            f(x[i], n)?
        };
    }
    Some(Value::from_coords(&out))
}

fn list_arith(op: BinOp, a: &Value, b: &Value) -> Result<Value, OpErr> {
    let (x, y) = (a.as_list().unwrap(), b.as_list().unwrap());
    if x.len() != y.len() {
        return Err(OpErr::Other(
            format!("lists have different lengths ({} and {})", x.len(), y.len()),
            Some("element-wise operators need equal lengths".into()),
        ));
    }
    let out = x
        .iter()
        .zip(y.iter())
        .map(|(p, q)| arith(op, p, q))
        .collect::<Result<_, _>>()?;
    Ok(Value::list(out))
}

/// List op scalar or scalar op list, one of the two being a list in either representation.
fn scalar_arith(op: BinOp, a: &Value, b: &Value) -> Result<Value, OpErr> {
    Ok(Value::list(match (a.as_list(), b.as_list()) {
        (Some(x), _) => x
            .iter()
            .map(|p| arith(op, p, b))
            .collect::<Result<_, _>>()?,
        (_, Some(y)) => y
            .iter()
            .map(|q| arith(op, a, q))
            .collect::<Result<_, _>>()?,
        _ => unreachable!("caller matched a list"),
    }))
}

/// The i64 fast path; an overflowing result is recomputed exactly on the slow path.
fn int_arith(op: BinOp, x: i64, y: i64) -> Result<Value, OpErr> {
    let div_zero = || OpErr::Other("division by zero".into(), None);
    let r = match op {
        BinOp::Add => x.checked_add(y),
        BinOp::Sub => x.checked_sub(y),
        BinOp::Mul => x.checked_mul(y),
        BinOp::Div => {
            if y == 0 {
                return Err(div_zero());
            }
            // Only `i64::MIN / -1` overflows.
            x.checked_div(y).map(|q| {
                // Floor, not truncate.
                if x % y != 0 && ((x < 0) != (y < 0)) {
                    q - 1
                } else {
                    q
                }
            })
        }
        BinOp::FDiv => {
            if y == 0 {
                return Err(div_zero());
            }
            return Ok(Value::Float(x as f64 / y as f64));
        }
        BinOp::Rem => {
            if y == 0 {
                return Err(div_zero());
            }
            let r = x.checked_rem(y).unwrap_or(0);
            Some(if r != 0 && ((r < 0) != (y < 0)) {
                r + y
            } else {
                r
            })
        }
        BinOp::Pow => u32::try_from(y).ok().and_then(|e| x.checked_pow(e)),
        BinOp::Shl | BinOp::Shr if y < 0 => return Err(negative_shift()),
        // Arithmetic shift: a distance past the width leaves only the sign.
        BinOp::Shr => Some(x >> y.min(63)),
        // Shifting back recovers `x` only when no bit fell off the top.
        BinOp::Shl if x == 0 => Some(0),
        BinOp::Shl => u32::try_from(y)
            .ok()
            .filter(|&y| y < 64)
            .map(|y| x.wrapping_shl(y))
            .filter(|r| r >> y == x),
        _ => unreachable!(),
    };
    match r {
        Some(n) => Ok(Value::Int(n)),
        None => big_arith(op, &BigInt::from(x), &BigInt::from(y)),
    }
}

/// Exact integer arithmetic with the same flooring and sign rules as `int_arith`.
fn big_arith(op: BinOp, x: &BigInt, y: &BigInt) -> Result<Value, OpErr> {
    let div_zero = || OpErr::Other("division by zero".into(), None);
    Ok(Value::big(match op {
        BinOp::Add => x + y,
        BinOp::Sub => x - y,
        BinOp::Mul => x * y,
        BinOp::Div if y.is_zero() => return Err(div_zero()),
        BinOp::Div => x.div_floor(y),
        BinOp::Rem if y.is_zero() => return Err(div_zero()),
        BinOp::Rem => x.mod_floor(y),
        BinOp::FDiv => {
            return float_arith(
                op,
                x.to_f64().unwrap_or(f64::NAN),
                y.to_f64().unwrap_or(f64::NAN),
            );
        }
        BinOp::Pow => return big_pow(x, y),
        BinOp::Shl | BinOp::Shr if y.sign() == Sign::Minus => return Err(negative_shift()),
        BinOp::Shl if x.is_zero() => BigInt::ZERO,
        BinOp::Shl => {
            let bits = y.to_u64().and_then(|n| n.checked_add(x.bits()));
            match (y.to_usize(), bits) {
                (Some(n), Some(bits)) if bits <= MAX_POW_BITS => x << n,
                _ => {
                    return Err(OpErr::Other("the result of `<<` is too large".into(), None));
                }
            }
        }
        // A distance beyond usize shifts out every bit; `>>` rounds toward negative infinity.
        BinOp::Shr => match y.to_usize() {
            Some(n) => x >> n,
            None if x.sign() == Sign::Minus => BigInt::from(-1),
            None => BigInt::ZERO,
        },
        _ => unreachable!(),
    }))
}

fn negative_shift() -> OpErr {
    OpErr::Other(
        "negative shift amount".into(),
        Some("shift distances must be 0 or more; use the opposite shift instead".into()),
    )
}

fn big_pow(base: &BigInt, exp: &BigInt) -> Result<Value, OpErr> {
    if exp.sign() == Sign::Minus {
        return Err(OpErr::Other(
            "negative exponent on integers".into(),
            Some("use a float base for a fractional result: `2.0 ** -1`".into()),
        ));
    }
    // Bases whose powers stay small, even for an exponent beyond u32.
    if let Some(b @ -1..=1) = base.to_i64() {
        return Ok(Value::Int(match b {
            0 => i64::from(exp.is_zero()),
            -1 if exp.bit(0) => -1,
            _ => 1,
        }));
    }
    let too_large = || {
        OpErr::Other(
            "the result of `**` is too large".into(),
            Some("for a remainder only, `pow(b, e, m)` stays small".into()),
        )
    };
    let e = exp.to_u32().ok_or_else(too_large)?;
    if base.bits().saturating_mul(u64::from(e)) > MAX_POW_BITS {
        return Err(too_large());
    }
    Ok(Value::big(base.pow(e)))
}

fn float_arith(op: BinOp, x: f64, y: f64) -> Result<Value, OpErr> {
    if matches!(op, BinOp::Shl | BinOp::Shr) {
        return Err(OpErr::Other(
            format!("`{}` needs integers", op.symbol()),
            Some("`floor` or `round` a float first".into()),
        ));
    }
    if y == 0.0 && matches!(op, BinOp::Div | BinOp::FDiv | BinOp::Rem) {
        return Err(OpErr::Other("division by zero".into(), None));
    }
    Ok(Value::Float(match op {
        BinOp::Add => x + y,
        BinOp::Sub => x - y,
        BinOp::Mul => x * y,
        BinOp::Div | BinOp::FDiv => x / y,
        BinOp::Rem => {
            let r = x % y;
            if r != 0.0 && ((r < 0.0) != (y < 0.0)) {
                r + y
            } else {
                r
            }
        }
        BinOp::Pow => x.powf(y),
        _ => unreachable!(),
    }))
}

fn bitwise(op: BinOp, a: &Value, b: &Value) -> Result<Value, OpErr> {
    use Value::*;
    match (op, a, b) {
        (BinOp::BitOr, Int(x), Int(y)) => Ok(Int(x | y)),
        (BinOp::BitAnd, Int(x), Int(y)) => Ok(Int(x & y)),
        (BinOp::BitXor, Int(x), Int(y)) => Ok(Int(x ^ y)),
        (BinOp::BitOr | BinOp::BitAnd | BinOp::BitXor, Int(_) | Big(_), Int(_) | Big(_)) => {
            // Two's complement semantics for negative values, as for i64.
            let (x, y) = big_pair(a, b);
            Ok(Value::big(match op {
                BinOp::BitOr => x | y,
                BinOp::BitAnd => x & y,
                _ => x ^ y,
            }))
        }
        (BinOp::BitOr, x, y) if x.is_list() && y.is_list() => {
            let (x, y) = (x.as_list().unwrap(), y.as_list().unwrap());
            let mut v = Vec::with_capacity(x.len() + y.len());
            v.extend(x.iter().cloned());
            v.extend(y.iter().cloned());
            Ok(Value::list(v))
        }
        (BinOp::BitOr, Str(x), Str(y)) => Ok(Value::str(format!("{x}{y}"))),
        (BinOp::BitOr, Set(x), Set(y)) => {
            let mut s: VSet = (**x).clone();
            s.extend(y.iter().cloned());
            Ok(Set(Rc::new(s)))
        }
        (BinOp::BitAnd, Set(x), Set(y)) => Ok(Set(Rc::new(
            x.iter().filter(|v| y.contains(*v)).cloned().collect(),
        ))),
        (BinOp::BitXor, Set(x), Set(y)) => {
            let mut s: VSet = x.iter().filter(|v| !y.contains(*v)).cloned().collect();
            s.extend(y.iter().filter(|v| !x.contains(*v)).cloned());
            Ok(Set(Rc::new(s)))
        }
        (BinOp::BitOr, Dict(x), Dict(y)) => {
            let mut d: self::Dict = (**x).clone();
            for (k, v) in &y.map {
                d.map.insert(k.clone(), v.clone());
            }
            Ok(Value::Dict(Rc::new(d)))
        }
        (BinOp::BitAnd, Dict(x), Dict(y)) => {
            let map = x
                .map
                .iter()
                .filter(|(k, _)| y.map.contains_key(*k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            Ok(Value::Dict(Rc::new(self::Dict {
                map,
                default: x.default.clone(),
            })))
        }
        _ => Err(types(op, a, b)),
    }
}

/// `a op b` where `a` is owned, so `|` on collections can extend in place when `a` is unshared.
/// On error the operand is handed back for diagnostics.
pub fn binary_owned(op: BinOp, a: Value, b: &Value) -> Result<Value, (Value, OpErr)> {
    if op == BinOp::BitOr {
        match (a, b) {
            (mut a, b) if a.is_list() && b.is_list() => {
                let r = b.as_list().unwrap();
                a.make_list_mut().unwrap().extend(r.iter().cloned());
                return Ok(a);
            }
            (Value::Set(mut s), Value::Set(r)) => {
                Rc::make_mut(&mut s).extend(r.iter().cloned());
                return Ok(Value::Set(s));
            }
            (Value::Dict(mut d), Value::Dict(r)) => {
                let d2 = Rc::make_mut(&mut d);
                for (k, v) in &r.map {
                    d2.map.insert(k.clone(), v.clone());
                }
                return Ok(Value::Dict(d));
            }
            (a, b) => return binary(op, &a, b).map_err(|e| (a, e)),
        }
    }
    binary(op, &a, b).map_err(|e| (a, e))
}

pub fn contains(needle: &Value, hay: &Value) -> Result<bool, OpErr> {
    use Value::*;
    Ok(match (needle, hay) {
        (_, l) if l.is_list() => l.as_list().unwrap().iter().any(|v| v == needle),
        (_, Set(s)) => s.contains(needle),
        (_, Dict(d)) => d.map.contains_key(needle),
        (Int(n), Range(r)) => r.contains(*n),
        (Float(f), Range(r)) => f.fract() == 0.0 && r.contains(*f as i64),
        (_, Range(_)) => false,
        (Str(n), Str(h)) => h.contains(&**n),
        _ => {
            return Err(OpErr::Types {
                ta: needle.type_name(),
                tb: hay.type_name(),
                hint: Some(match hay {
                    Str(_) => "only a string can be searched for in a string".into(),
                    _ => "`in` works on lists, sets, ranges, dicts (keys) and strings".into(),
                }),
            });
        }
    })
}

pub fn negate(a: &Value) -> Result<Value, OpErr> {
    match a {
        Value::Int(n) => Ok(n
            .checked_neg()
            .map_or_else(|| Value::big(-BigInt::from(*n)), Value::Int)),
        Value::Big(b) => Ok(Value::big(-&**b)),
        Value::Float(f) => Ok(Value::Float(-f)),
        l if l.is_list() => Ok(Value::list(
            l.as_list()
                .unwrap()
                .iter()
                .map(negate)
                .collect::<Result<_, _>>()?,
        )),
        _ => Err(OpErr::Types {
            ta: a.type_name(),
            tb: "",
            hint: None,
        }),
    }
}

// ---- indexing ----

pub enum IndexErr {
    OutOfBounds {
        index: i64,
        len: usize,
    },
    MissingKey,
    /// A negative slice bound on a range with no end.
    FromEnd,
    NotIndexable,
    BadIndexType,
    Immutable,
    Other(String),
}

/// Resolves a possibly negative index; `None` when out of bounds.
pub fn resolve_index(i: i64, len: usize) -> Option<usize> {
    let r = if i < 0 { i + len as i64 } else { i };
    (r >= 0 && (r as usize) < len).then_some(r as usize)
}

/// Half-open bounds of a slice; negative bounds count from the end, overlong bounds are clamped.
pub fn slice_bounds(r: &RangeVal, len: usize) -> Result<(usize, usize), IndexErr> {
    if r.step != 1 {
        return Err(IndexErr::Other(
            "slices cannot have a step; use `.step(n)` on the result".into(),
        ));
    }
    let n = len as i64;
    let norm = |i: i64| if i < 0 { i + n } else { i }.clamp(0, n);
    let a = norm(r.start);
    let b = match r.end {
        None => n,
        Some(e) => {
            let e = if e < 0 { e + n } else { e };
            norm(if r.inclusive { e.saturating_add(1) } else { e })
        }
    };
    Ok((a as usize, b.max(a) as usize))
}

/// Slices a range by an index range with the semantics of slicing the list of its elements.
fn slice_range(r: &RangeVal, idx: &RangeVal) -> Result<RangeVal, IndexErr> {
    match r.len() {
        Some(len) => {
            let (a, b) = slice_bounds(idx, len as usize)?;
            Ok(r.sub(a as u64, Some(b as u64)))
        }
        None => {
            // Without an end there is nothing to count back from.
            slice_bounds(idx, 0)?; // only for its step check
            if idx.start < 0 || idx.end.is_some_and(|e| e < 0) {
                return Err(IndexErr::FromEnd);
            }
            let end = idx
                .end
                .map(|e| e.saturating_add(i64::from(idx.inclusive)) as u64);
            Ok(r.sub(idx.start as u64, end))
        }
    }
}

pub fn index(base: &Value, idx: &Value) -> Result<Value, IndexErr> {
    match (base, idx) {
        (l, Value::Int(i)) if l.is_list() => {
            let l = l.as_list().unwrap();
            resolve_index(*i, l.len())
                .map(|i| l[i].clone())
                .ok_or(IndexErr::OutOfBounds {
                    index: *i,
                    len: l.len(),
                })
        }
        (l, Value::Range(r)) if l.is_list() => {
            let l = l.as_list().unwrap();
            let (a, b) = slice_bounds(r, l.len())?;
            Ok(Value::list(l[a..b].to_vec()))
        }
        (Value::Str(s), Value::Int(i)) => {
            let len = s.chars().count();
            resolve_index(*i, len)
                .and_then(|i| s.chars().nth(i))
                .map(|c| Value::str(c.to_string()))
                .ok_or(IndexErr::OutOfBounds { index: *i, len })
        }
        (Value::Str(s), Value::Range(r)) => {
            let len = s.chars().count();
            let (a, b) = slice_bounds(r, len)?;
            Ok(Value::str(
                s.chars().skip(a).take(b - a).collect::<String>(),
            ))
        }
        (Value::Dict(d), k) => d
            .map
            .get(k)
            .or(d.default.as_ref())
            .cloned()
            .ok_or(IndexErr::MissingKey),
        (Value::Range(r), Value::Int(i)) => {
            let len = r.len();
            let pos = if *i < 0 {
                len.map(|n| *i + n as i64)
            } else {
                Some(*i)
            };
            pos.and_then(|p| u64::try_from(p).ok())
                .and_then(|p| r.get(p))
                .map(Value::Int)
                .ok_or(IndexErr::OutOfBounds {
                    index: *i,
                    len: len.unwrap_or(0) as usize,
                })
        }
        (Value::Range(r), Value::Range(i)) => slice_range(r, i).map(|r| Value::Range(Rc::new(r))),
        (l, _) if l.is_list() => Err(IndexErr::BadIndexType),
        (Value::Str(_) | Value::Range(_), _) => Err(IndexErr::BadIndexType),
        _ => Err(IndexErr::NotIndexable),
    }
}

/// Mutable child at `idx`, for nested assignment. A missing key of a defaulted dict is
/// created from the default.
fn child_mut<'a>(slot: &'a mut Value, idx: &Value) -> Result<&'a mut Value, IndexErr> {
    match (slot, idx) {
        (l, Value::Int(i)) if l.is_list() => {
            let l = l.make_list_mut().unwrap();
            let len = l.len();
            let i = resolve_index(*i, len).ok_or(IndexErr::OutOfBounds {
                index: match idx {
                    Value::Int(i) => *i,
                    _ => 0,
                },
                len,
            })?;
            Ok(&mut l[i])
        }
        (Value::Dict(d), k) => {
            let d = Rc::make_mut(d);
            if !d.map.contains_key(k) {
                let def = d.default.clone().ok_or(IndexErr::MissingKey)?;
                d.map.insert(k.clone(), def);
            }
            Ok(d.map.get_mut(k).unwrap())
        }
        (l, _) if l.is_list() => Err(IndexErr::BadIndexType),
        (Value::Str(_), _) => Err(IndexErr::Immutable),
        _ => Err(IndexErr::NotIndexable),
    }
}

/// `slot[i][j]... = new`; on failure reports which index of `idxs` was at fault.
pub fn assign_index(slot: &mut Value, idxs: &[Value], new: Value) -> Result<(), (usize, IndexErr)> {
    let mut cur = slot;
    for (n, idx) in idxs[..idxs.len() - 1].iter().enumerate() {
        cur = child_mut(cur, idx).map_err(|e| (n, e))?;
    }
    let last = idxs.len() - 1;
    let idx = &idxs[last];
    let fail = |e| (last, e);
    match (cur, idx) {
        (l, Value::Int(i)) if l.is_list() => {
            let l = l.make_list_mut().unwrap();
            let len = l.len();
            let at = resolve_index(*i, len)
                .ok_or_else(|| fail(IndexErr::OutOfBounds { index: *i, len }))?;
            l[at] = new;
            Ok(())
        }
        (Value::Dict(d), k) => {
            Rc::make_mut(d).map.insert(k.clone(), new);
            Ok(())
        }
        (l, _) if l.is_list() => Err(fail(IndexErr::BadIndexType)),
        (Value::Str(_), _) => Err(fail(IndexErr::Immutable)),
        _ => Err(fail(IndexErr::NotIndexable)),
    }
}
