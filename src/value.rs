//! Runtime values. All collections are `Rc` and mutated through `Rc::make_mut`, which gives
//! value semantics with copy on first write while shared.

use std::{
    cell::RefCell,
    cmp::Ordering,
    collections::HashMap,
    fmt::Write as _,
    hash::{Hash, Hasher},
    rc::Rc,
};

use indexmap::{IndexMap, IndexSet};
use num_bigint::{BigInt, Sign};
use num_traits::{FromPrimitive, ToPrimitive};

use crate::{ast::LambdaDef, builtins::Builtin, eval::Captured};

/// FxHash (rustc's hasher): far cheaper than SipHash for small keys; Fox has no untrusted input.
#[derive(Default, Clone, Copy)]
pub struct FxHasher(u64);

impl Hasher for FxHasher {
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            let mut b = [0u8; 8];
            b[..c.len()].copy_from_slice(c);
            self.write_u64(u64::from_le_bytes(b));
        }
    }
    fn write_u8(&mut self, n: u8) {
        self.write_u64(n as u64)
    }
    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64)
    }
    fn write_i64(&mut self, n: i64) {
        self.write_u64(n as u64)
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

pub type Fx = std::hash::BuildHasherDefault<FxHasher>;
/// Dicts and other `Value`-keyed maps.
pub type VMap<V> = IndexMap<Value, V, Fx>;
/// Sets and other `Value` sets.
pub type VSet = IndexSet<Value, Fx>;

#[derive(Clone)]
pub enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    /// Only integers outside the i64 range; everything that fits is `Int` (see `Value::big`).
    Big(Rc<BigInt>),
    Float(f64),
    Str(Rc<str>),
    List(Rc<Vec<Value>>),
    /// A list of 2 or 3 `Int`s that fit in i32, stored inline (see `Value::list`). Still a list
    /// to scripts; `as_list` is the read access, `make_list_mut` promotes it for mutation.
    Point2([i32; 2]),
    Point3([i32; 3]),
    Dict(Rc<Dict>),
    Set(Rc<VSet>),
    Range(Rc<RangeVal>),
    Func(Rc<Func>),
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<Value>() == 24);

/// Borrowed view of a list's elements, whichever representation holds them.
pub enum ListRef<'a> {
    Heap(&'a [Value]),
    Inline([Value; 3], usize),
}

impl std::ops::Deref for ListRef<'_> {
    type Target = [Value];
    fn deref(&self) -> &[Value] {
        match self {
            ListRef::Heap(s) => s,
            ListRef::Inline(a, n) => &a[..*n],
        }
    }
}

#[derive(Clone, Default)]
pub struct Dict {
    pub map: VMap<Value>,
    /// Value read for missing keys (`[:0]`).
    pub default: Option<Value>,
}

pub enum Func {
    User(Closure),
    Builtin(&'static Builtin),
    /// `memo(f)`: results cached by argument list. The cache lives in the shared `Rc<Func>`, so
    /// every copy of the function value (including a global it is called through) uses it.
    Memo(Memo),
}

pub struct Memo {
    pub f: Value,
    pub cache: RefCell<HashMap<MemoKey, Value, Fx>>,
}

/// A memo cache key: the argument list with its hash computed once, so growing the table does
/// not rehash every (possibly long) argument list.
#[derive(PartialEq, Eq)]
pub struct MemoKey {
    hash: u64,
    pub args: Vec<Value>,
}

impl MemoKey {
    pub fn new(args: Vec<Value>) -> MemoKey {
        MemoKey {
            hash: hash_one(&args),
            args,
        }
    }
}

impl Hash for MemoKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.hash);
    }
}

pub struct Closure {
    pub def: Rc<LambdaDef>,
    /// Variables of the creating function that the body mentions, with the callee slot each
    /// fills: a copy made at creation, or the shared cell.
    pub captured: Vec<(u32, Captured)>,
}

/// `start`, then `start + step`, ... up to `end` (excluded unless `inclusive`).
/// A negative step counts down (`end` is then a lower bound); no `end` is unbounded.
#[derive(Clone, Debug)]
pub struct RangeVal {
    pub start: i64,
    pub end: Option<i64>,
    pub inclusive: bool,
    pub step: i64,
}

impl RangeVal {
    /// Number of elements; `None` when unbounded.
    pub fn len(&self) -> Option<u64> {
        let end = self.end?;
        let (s, e, st) = (self.start as i128, end as i128, self.step as i128);
        let inc = i128::from(self.inclusive);
        let n = if st > 0 {
            let lim = e + inc;
            if lim <= s { 0 } else { (lim - s + st - 1) / st }
        } else {
            let lim = e - inc;
            if lim >= s {
                0
            } else {
                (s - lim - st - 1) / -st
            }
        };
        Some(n as u64)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == Some(0)
    }

    pub fn get(&self, i: u64) -> Option<i64> {
        if self.len().is_some_and(|n| i >= n) {
            return None;
        }
        i64::try_from(self.start as i128 + i as i128 * self.step as i128).ok()
    }

    /// The elements at positions `a..b` (`None`: to the end) as a range with the same step.
    /// Positions past the end of a bounded range must be clamped by the caller.
    pub fn sub(&self, a: u64, b: Option<u64>) -> RangeVal {
        let at = |i: u64| self.start as i128 + i as i128 * self.step as i128;
        let clamp = |x: i128| x.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        let start = clamp(at(a));
        match b {
            None => RangeVal {
                start,
                ..self.clone()
            },
            // Empty: an exclusive range ending where it starts.
            Some(b) if b <= a => RangeVal {
                start,
                end: Some(start),
                inclusive: false,
                step: self.step,
            },
            // Ending inclusively on the last kept element avoids computing an end past the last one.
            Some(b) => RangeVal {
                start,
                end: Some(clamp(at(b - 1))),
                inclusive: true,
                step: self.step,
            },
        }
    }

    pub fn contains(&self, x: i64) -> bool {
        let d = x as i128 - self.start as i128;
        let st = self.step as i128;
        if d % st != 0 || d / st < 0 {
            return false;
        }
        let i = (d / st) as u64;
        self.len().is_none_or(|n| i < n)
    }

    /// Reversed range in O(1); unbounded ranges have no last element.
    pub fn rev(&self) -> Option<RangeVal> {
        let n = self.len()?;
        if n == 0 {
            return Some(self.clone());
        }
        Some(RangeVal {
            start: self.get(n - 1)?,
            end: Some(self.start),
            inclusive: true,
            step: -self.step,
        })
    }
}

pub enum ValIter {
    List(Rc<Vec<Value>>, usize),
    /// Inline point: coordinates, length, next index.
    Point([i32; 3], usize, usize),
    Set(Rc<VSet>, usize),
    Dict(Rc<Dict>, usize),
    Str(Rc<str>, usize),
    Range(Rc<RangeVal>, u64),
}

impl Iterator for ValIter {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        match self {
            ValIter::List(l, i) => {
                let v = l.get(*i)?.clone();
                *i += 1;
                Some(v)
            }
            ValIter::Point(c, n, i) => {
                let v = Value::Int(i64::from(*c.get(*i).filter(|_| *i < *n)?));
                *i += 1;
                Some(v)
            }
            ValIter::Set(s, i) => {
                let v = s.get_index(*i)?.clone();
                *i += 1;
                Some(v)
            }
            ValIter::Dict(d, i) => {
                let (k, v) = d.map.get_index(*i)?;
                *i += 1;
                Some(Value::list(vec![k.clone(), v.clone()]))
            }
            ValIter::Str(s, pos) => {
                let c = s[*pos..].chars().next()?;
                *pos += c.len_utf8();
                Some(Value::str(c.to_string()))
            }
            ValIter::Range(r, i) => {
                let v = r.get(*i)?;
                *i += 1;
                Some(Value::Int(v))
            }
        }
    }
}

impl Value {
    pub fn str(s: impl Into<Rc<str>>) -> Value {
        Value::Str(s.into())
    }

    /// Canonical integer: demotes to `Int` when it fits, so `==` and hashing need no mixed case.
    pub fn big(b: BigInt) -> Value {
        match i64::try_from(&b) {
            Ok(n) => Value::Int(n),
            Err(_) => Value::Big(Rc::new(b)),
        }
    }

    /// Either integer representation as a `BigInt` (allocates; for slow paths).
    pub fn to_bigint(&self) -> Option<BigInt> {
        match self {
            Value::Int(n) => Some(BigInt::from(*n)),
            Value::Big(b) => Some((**b).clone()),
            _ => None,
        }
    }

    /// Any number as a float (a huge big integer becomes infinity).
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(n) => Some(*n as f64),
            Value::Big(b) => Some(b.to_f64().unwrap_or(f64::NAN)),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// Canonical list: 2 or 3 `Int`s that fit in i32 become an inline point, so `==` and
    /// hashing treat both representations as the same element sequence.
    pub fn list(v: Vec<Value>) -> Value {
        let i32_at = |x: &Value| match x {
            Value::Int(n) => i32::try_from(*n).ok(),
            _ => None,
        };
        match v.as_slice() {
            [a, b] => {
                if let (Some(a), Some(b)) = (i32_at(a), i32_at(b)) {
                    return Value::Point2([a, b]);
                }
            }
            [a, b, c] => {
                if let (Some(a), Some(b), Some(c)) = (i32_at(a), i32_at(b), i32_at(c)) {
                    return Value::Point3([a, b, c]);
                }
            }
            _ => {}
        }
        Value::List(Rc::new(v))
    }

    /// Like `list`, but allocates only when the elements do not form a point.
    pub fn list_from_slice(v: &[Value]) -> Value {
        let i32_at = |x: &Value| match x {
            Value::Int(n) => i32::try_from(*n).ok(),
            _ => None,
        };
        match v {
            [a, b] if let (Some(a), Some(b)) = (i32_at(a), i32_at(b)) => Value::Point2([a, b]),
            [a, b, c] if let (Some(a), Some(b), Some(c)) = (i32_at(a), i32_at(b), i32_at(c)) => {
                Value::Point3([a, b, c])
            }
            _ => Value::List(Rc::new(v.to_vec())),
        }
    }

    /// A point from already-checked coordinates (2 or 3).
    pub fn from_coords(c: &[i32]) -> Value {
        match *c {
            [a, b] => Value::Point2([a, b]),
            [a, b, c] => Value::Point3([a, b, c]),
            _ => unreachable!("points have 2 or 3 coordinates"),
        }
    }

    /// A list of integers, inline when it is a canonical point.
    pub fn from_ints(v: &[i64]) -> Value {
        let c = |n: &i64| i32::try_from(*n).ok();
        match v {
            [a, b] if let (Some(a), Some(b)) = (c(a), c(b)) => Value::Point2([a, b]),
            [a, b, d] if let (Some(a), Some(b), Some(d)) = (c(a), c(b), c(d)) => {
                Value::Point3([a, b, d])
            }
            _ => Value::List(Rc::new(v.iter().map(|n| Value::Int(*n)).collect())),
        }
    }

    /// The elements of a list in either representation.
    pub fn as_list(&self) -> Option<ListRef<'_>> {
        let int = |n: &i32| Value::Int(i64::from(*n));
        match self {
            Value::List(l) => Some(ListRef::Heap(l)),
            Value::Point2([a, b]) => Some(ListRef::Inline([int(a), int(b), Value::Nil], 2)),
            Value::Point3([a, b, c]) => Some(ListRef::Inline([int(a), int(b), int(c)], 3)),
            _ => None,
        }
    }

    /// Mutable elements of a list; an inline point is first promoted to a heap list.
    pub fn make_list_mut(&mut self) -> Option<&mut Vec<Value>> {
        if let Some(ListRef::Inline(a, n)) = self.as_list() {
            *self = Value::List(Rc::new(a[..n].to_vec()));
        }
        match self {
            Value::List(l) => Some(Rc::make_mut(l)),
            _ => None,
        }
    }

    pub fn is_list(&self) -> bool {
        matches!(self, Value::List(_) | Value::Point2(_) | Value::Point3(_))
    }

    pub fn builtin(b: &'static Builtin) -> Value {
        Value::Func(Rc::new(Func::Builtin(b)))
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Nil => "nil",
            Value::Bool(_) => "bool",
            Value::Int(_) | Value::Big(_) | Value::Float(_) => "num",
            Value::Str(_) => "str",
            Value::List(_) | Value::Point2(_) | Value::Point3(_) => "list",
            Value::Dict(_) => "dict",
            Value::Set(_) => "set",
            Value::Range(_) => "range",
            Value::Func(_) => "fn",
        }
    }

    /// `None` for functions, which have no truth value.
    pub fn truth(&self) -> Option<bool> {
        Some(match self {
            Value::Nil => false,
            Value::Bool(b) => *b,
            Value::Int(n) => *n != 0,
            Value::Big(_) => true,
            Value::Float(n) => *n != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::List(l) => !l.is_empty(),
            Value::Point2(_) | Value::Point3(_) => true,
            Value::Dict(d) => !d.map.is_empty(),
            Value::Set(s) => !s.is_empty(),
            Value::Range(r) => !r.is_empty(),
            Value::Func(_) => return None,
        })
    }

    /// Iterates lists, ranges, sets, dicts (as `[key, value]` pairs) and strings (characters).
    pub fn iter(&self) -> Option<ValIter> {
        Some(match self {
            Value::List(l) => ValIter::List(l.clone(), 0),
            Value::Point2([a, b]) => ValIter::Point([*a, *b, 0], 2, 0),
            Value::Point3(c) => ValIter::Point(*c, 3, 0),
            Value::Set(s) => ValIter::Set(s.clone(), 0),
            Value::Dict(d) => ValIter::Dict(d.clone(), 0),
            Value::Str(s) => ValIter::Str(s.clone(), 0),
            Value::Range(r) => ValIter::Range(r.clone(), 0),
            _ => return None,
        })
    }

    /// Element count, `None` for unbounded ranges and non-collections.
    pub fn count(&self) -> Option<usize> {
        match self {
            Value::List(l) => Some(l.len()),
            Value::Point2(_) => Some(2),
            Value::Point3(_) => Some(3),
            Value::Set(s) => Some(s.len()),
            Value::Dict(d) => Some(d.map.len()),
            Value::Str(s) => Some(s.chars().count()),
            Value::Range(r) => r.len().map(|n| n as usize),
            _ => None,
        }
    }

    /// Source-literal form: strings quoted, so containers re-parse.
    pub fn repr(&self) -> String {
        let mut s = String::new();
        self.write_repr(&mut s);
        s
    }

    /// Strings raw, everything else as `repr`.
    pub fn display(&self) -> String {
        match self {
            Value::Str(s) => s.to_string(),
            v => v.repr(),
        }
    }

    pub fn write_display(&self, out: &mut String) {
        match self {
            Value::Str(s) => out.push_str(s),
            v => v.write_repr(out),
        }
    }

    pub fn write_repr(&self, out: &mut String) {
        match self {
            Value::Nil => out.push_str("nil"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Int(n) => {
                let _ = write!(out, "{n}");
            }
            Value::Big(b) => {
                let _ = write!(out, "{b}");
            }
            Value::Float(f) => out.push_str(&fmt_float(*f)),
            Value::Str(s) => write_quoted(out, s),
            Value::List(_) | Value::Point2(_) | Value::Point3(_) => {
                write_seq(out, "[", self.as_list().unwrap().iter(), "]")
            }
            Value::Set(s) => write_seq(out, "&[", s.iter(), "]"),
            Value::Dict(d) => {
                if d.map.is_empty() {
                    out.push_str("[:");
                    if let Some(def) = &d.default {
                        def.write_repr(out);
                    }
                    out.push(']');
                    return;
                }
                out.push('[');
                for (i, (k, v)) in d.map.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    k.write_repr(out);
                    out.push_str(": ");
                    v.write_repr(out);
                }
                out.push(']');
            }
            Value::Range(r) => write_range(out, r),
            Value::Func(f) => match &**f {
                Func::Builtin(b) => {
                    let _ = write!(out, "<builtin {}>", b.name);
                }
                Func::Memo(_) => out.push_str("<memo>"),
                Func::User(c) => match &c.def.name {
                    Some(n) => {
                        let _ = write!(out, "<fn {n}>");
                    }
                    None => out.push_str("<fn>"),
                },
            },
        }
    }

    /// Type plus a short rendering, for error messages: `list [1, 2, 3, …] (list of 120)`.
    pub fn describe(&self) -> String {
        match self {
            Value::Nil => "nil".into(),
            Value::List(_)
            | Value::Point2(_)
            | Value::Point3(_)
            | Value::Set(_)
            | Value::Dict(_) => {
                let p = self.preview();
                if p.ends_with(')') {
                    p
                } else {
                    format!("{} {p}", self.type_name())
                }
            }
            v => format!("{} {}", v.type_name(), v.preview()),
        }
    }

    /// Truncated literal form; collections that did not fit say how big they are.
    pub fn preview(&self) -> String {
        const BUDGET: usize = 28;
        let (open, close, items): (&str, &str, Vec<String>) = match self {
            Value::Str(s) => {
                let mut out = String::new();
                if s.chars().count() > 20 {
                    let cut: String = s.chars().take(20).collect();
                    write_quoted(&mut out, &cut);
                    out.insert(out.len() - 1, '…');
                } else {
                    write_quoted(&mut out, s);
                }
                return out;
            }
            Value::List(_) | Value::Point2(_) | Value::Point3(_) => (
                "[",
                "]",
                take_previews(self.as_list().unwrap().iter(), BUDGET),
            ),
            Value::Set(s) => ("&[", "]", take_previews(s.iter(), BUDGET)),
            Value::Dict(d) => {
                if d.map.is_empty() {
                    return self.repr();
                }
                let it = d.map.iter().map(|(k, v)| (k.short(), v.short()));
                let mut used = 0;
                let mut v = Vec::new();
                for (k, val) in it {
                    let piece = format!("{k}: {val}");
                    if used + piece.len() > BUDGET && !v.is_empty() {
                        v.push("…".to_string());
                        break;
                    }
                    used += piece.len() + 2;
                    v.push(piece);
                }
                ("[", "]", v)
            }
            Value::Big(b) => {
                let digits = b.to_string();
                return match digits.char_indices().nth(PREVIEW_DIGITS) {
                    Some((cut, _)) => format!("{}…", &digits[..cut]),
                    None => digits,
                };
            }
            v => return v.repr(),
        };
        let truncated = items.last().is_some_and(|s| s == "…");
        let body = items.join(", ");
        if truncated {
            let n = self.count().unwrap_or(0);
            format!("{open}{body}{close} ({} of {n})", self.type_name())
        } else {
            format!("{open}{body}{close}")
        }
    }

    /// Element rendering inside a preview: nested collections collapse.
    fn short(&self) -> String {
        match self {
            Value::List(_) | Value::Point2(_) | Value::Point3(_) => "[…]".into(),
            Value::Set(_) => "&[…]".into(),
            Value::Dict(_) => "[…: …]".into(),
            v => v.preview(),
        }
    }

    /// Ordering of numbers, strings, lists (lexicographic) and bools; `None` if incomparable.
    pub fn compare(&self, other: &Value) -> Option<Ordering> {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => Some(a.cmp(b)),
            (Value::Big(a), Value::Big(b)) => Some(a.cmp(b)),
            // A big integer lies beyond every i64, so its sign decides.
            (Value::Int(_), Value::Big(b)) => Some(if b.sign() == Sign::Plus {
                Ordering::Less
            } else {
                Ordering::Greater
            }),
            (Value::Big(_), Value::Int(_)) => other.compare(self).map(Ordering::reverse),
            (Value::Big(a), Value::Float(b)) => cmp_big_float(a, *b),
            (Value::Float(a), Value::Big(b)) => cmp_big_float(b, *a).map(Ordering::reverse),
            (Value::Int(a), Value::Float(b)) => (*a as f64).partial_cmp(b),
            (Value::Float(a), Value::Int(b)) => a.partial_cmp(&(*b as f64)),
            (Value::Float(a), Value::Float(b)) => a.partial_cmp(b),
            (Value::Str(a), Value::Str(b)) => Some(a.cmp(b)),
            (Value::Bool(a), Value::Bool(b)) => Some(a.cmp(b)),
            (a, b) if a.is_list() && b.is_list() => {
                let (a, b) = (a.as_list()?, b.as_list()?);
                for (x, y) in a.iter().zip(b.iter()) {
                    match x.compare(y)? {
                        Ordering::Equal => {}
                        o => return Some(o),
                    }
                }
                Some(a.len().cmp(&b.len()))
            }
            _ => None,
        }
    }
}

/// Exact comparison, so ordering agrees with `==` for huge floats.
fn cmp_big_float(b: &BigInt, f: f64) -> Option<Ordering> {
    if f.is_nan() {
        return None;
    }
    if f.is_infinite() {
        return Some(if f > 0.0 {
            Ordering::Less
        } else {
            Ordering::Greater
        });
    }
    let whole = BigInt::from_f64(f.trunc())?;
    Some(b.cmp(&whole).then(0.0.partial_cmp(&f.fract())?))
}

/// Forms that re-parse to the same elements: `a..b`, `(a..b).step(n)`, `(a..=b).rev`.
fn write_range(out: &mut String, r: &RangeVal) {
    let (lo, hi, inclusive, step) = if r.step > 0 {
        (r.start, r.end, r.inclusive, r.step)
    } else {
        match r.len().filter(|n| *n > 0).and_then(|n| r.get(n - 1)) {
            Some(last) => (last, Some(r.start), true, -r.step),
            None => (0, Some(0), false, 1),
        }
    };
    let wrapped = step != 1 || r.step < 0;
    if wrapped {
        out.push('(');
    }
    let _ = write!(out, "{lo}..");
    if let Some(h) = hi {
        let _ = write!(out, "{}{h}", if inclusive { "=" } else { "" });
    }
    if wrapped {
        out.push(')');
        if step != 1 {
            let _ = write!(out, ".step({step})");
        }
        if r.step < 0 {
            out.push_str(".rev");
        }
    }
}

fn take_previews<'a>(it: impl Iterator<Item = &'a Value>, budget: usize) -> Vec<String> {
    let mut used = 0;
    let mut out = Vec::new();
    for v in it {
        let p = v.short();
        if used + p.len() > budget && !out.is_empty() {
            out.push("…".to_string());
            break;
        }
        used += p.len() + 2;
        out.push(p);
    }
    out
}

pub fn fmt_float(f: f64) -> String {
    if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e16 {
        format!("{f:.1}")
    } else {
        format!("{f}")
    }
}

fn write_quoted(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '{' => out.push_str("\\{"),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_seq<'a>(
    out: &mut String,
    open: &str,
    items: impl Iterator<Item = &'a Value>,
    close: &str,
) {
    out.push_str(open);
    for (i, v) in items.enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        v.write_repr(out);
    }
    out.push_str(close);
}

/// Exact `i64` value of an integral float.
/// Digits of a big integer shown in error previews.
const PREVIEW_DIGITS: usize = 30;

fn float_as_int(f: f64) -> Option<i64> {
    // `i64::MAX as f64` is 2^63, the first float past the range.
    ((i64::MIN as f64..i64::MAX as f64).contains(&f) && f.fract() == 0.0).then_some(f as i64)
}

impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}", self.repr())
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Nil, Value::Nil) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a == b || (a.is_nan() && b.is_nan()),
            (Value::Int(a), Value::Float(b)) | (Value::Float(b), Value::Int(a)) => {
                float_as_int(*b) == Some(*a)
            }
            (Value::Big(a), Value::Big(b)) => a == b,
            (Value::Big(a), Value::Float(f)) | (Value::Float(f), Value::Big(a)) => {
                f.is_finite() && f.fract() == 0.0 && BigInt::from_f64(*f).as_ref() == Some(&**a)
            }
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Point2(a), Value::Point2(b)) => a == b,
            (Value::Point3(a), Value::Point3(b)) => a == b,
            (Value::List(a), Value::List(b)) => Rc::ptr_eq(a, b) || a == b,
            // A point equals a heap list with the same elements (built by mutation).
            (a, b) if a.is_list() && b.is_list() => *a.as_list().unwrap() == *b.as_list().unwrap(),
            (Value::Set(a), Value::Set(b)) => a.len() == b.len() && a.iter().all(|x| b.contains(x)),
            (Value::Dict(a), Value::Dict(b)) => {
                a.map.len() == b.map.len()
                    && a.map
                        .iter()
                        .all(|(k, v)| b.map.get(k).is_some_and(|w| v == w))
            }
            (Value::Range(a), Value::Range(b)) => {
                let (la, lb) = (a.len(), b.len());
                la == lb && (la == Some(0) || (a.start == b.start && a.step == b.step))
            }
            (Value::Func(a), Value::Func(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl Eq for Value {}

impl Hash for Value {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Value::Nil => 0u8.hash(state),
            Value::Bool(b) => b.hash(state),
            // Integral floats hash like the equal integer.
            Value::Int(n) => n.hash(state),
            Value::Big(b) => b.hash(state),
            Value::Float(f) => match float_as_int(*f) {
                Some(n) => n.hash(state),
                None if f.is_nan() => 1u8.hash(state),
                // Integral floats beyond i64 equal a big integer, so they hash like it.
                None if f.is_finite() && f.fract() == 0.0 => {
                    BigInt::from_f64(*f).unwrap_or_default().hash(state)
                }
                None => f.to_bits().hash(state),
            },
            Value::Str(s) => s.hash(state),
            Value::List(_) | Value::Point2(_) | Value::Point3(_) => {
                let l = self.as_list().unwrap();
                l.len().hash(state);
                for v in l.iter() {
                    v.hash(state);
                }
            }
            // Unordered collections: combine element hashes commutatively.
            Value::Set(s) => {
                let sum = s.iter().fold(0u64, |a, v| a.wrapping_add(hash_one(v)));
                (s.len(), sum).hash(state);
            }
            Value::Dict(d) => {
                let sum = d
                    .map
                    .iter()
                    .fold(0u64, |a, (k, v)| a.wrapping_add(hash_one(&(k, v))));
                (d.map.len(), sum).hash(state);
            }
            Value::Range(r) => match r.len() {
                Some(0) => 0u8.hash(state),
                n => (r.start, r.step, n).hash(state),
            },
            Value::Func(f) => Rc::as_ptr(f).hash(state),
        }
    }
}

fn hash_one<T: Hash>(v: &T) -> u64 {
    let mut h = FxHasher::default();
    v.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_of(vs: Vec<Value>) -> Value {
        Value::Set(Rc::new(vs.into_iter().collect()))
    }

    #[test]
    fn int_and_float_are_one_key() {
        assert_eq!(Value::Int(1), Value::Float(1.0));
        assert_eq!(hash_one(&Value::Int(1)), hash_one(&Value::Float(1.0)));
        assert_ne!(Value::Int(1), Value::Float(1.5));
    }

    #[test]
    fn big_is_canonical_and_equals_integral_floats() {
        let big = |s: &str| Value::big(s.parse().unwrap());
        assert!(matches!(big("5"), Value::Int(5)));
        assert_eq!(
            big("18446744073709551616"),
            Value::Float(18446744073709551616.0)
        );
        assert_eq!(
            hash_one(&big("18446744073709551616")),
            hash_one(&Value::Float(18446744073709551616.0))
        );
        assert_eq!(
            big("-9223372036854775809").compare(&Value::Int(i64::MIN)),
            Some(Ordering::Less)
        );
        assert_eq!(
            Value::Float(1e30).compare(&big("2000000000000000000000000000000")),
            Some(Ordering::Less)
        );
    }

    #[test]
    fn unordered_collections_ignore_order() {
        let a = set_of(vec![Value::Int(1), Value::Int(2)]);
        let b = set_of(vec![Value::Int(2), Value::Float(1.0)]);
        assert_eq!(a, b);
        assert_eq!(hash_one(&a), hash_one(&b));
    }

    #[test]
    fn size_is_24_and_lists_canonicalize() {
        assert_eq!(std::mem::size_of::<Value>(), 24);
        let l = |v: Vec<Value>| Value::list(v);
        assert!(matches!(
            l(vec![Value::Int(1), Value::Int(2)]),
            Value::Point2(_)
        ));
        assert!(matches!(
            l(vec![Value::Int(1), Value::Int(-2), Value::Int(3)]),
            Value::Point3(_)
        ));
        for v in [
            vec![Value::Int(1), Value::Float(2.0)],
            vec![Value::Int(1), Value::str("a")],
            vec![Value::Int(1 << 40), Value::Int(1)],
            vec![Value::Int(1); 4],
            vec![Value::Int(1)],
        ] {
            assert!(matches!(l(v), Value::List(_)));
        }
    }

    #[test]
    fn point_equals_heap_list() {
        let point = Value::list(vec![Value::Int(1), Value::Int(2)]);
        let mut heap = Value::List(Rc::new(vec![Value::str("a"), Value::Int(2)]));
        heap.make_list_mut().unwrap()[0] = Value::Int(1);
        assert!(matches!(point, Value::Point2(_)) && matches!(heap, Value::List(_)));
        assert_eq!(point, heap);
        assert_eq!(heap, point);
        assert_eq!(hash_one(&point), hash_one(&heap));
        assert_eq!(point.compare(&heap), Some(Ordering::Equal));
        let mut p = point.clone();
        p.make_list_mut().unwrap().push(Value::Int(3));
        assert_eq!(p.repr(), "[1, 2, 3]");
        assert_eq!(point.repr(), "[1, 2]");
    }

    #[test]
    fn range_len_and_rev() {
        let r = RangeVal {
            start: 0,
            end: Some(10),
            inclusive: false,
            step: 3,
        };
        assert_eq!(r.len(), Some(4));
        let rev = r.rev().unwrap();
        assert_eq!(
            (0..4).map(|i| rev.get(i).unwrap()).collect::<Vec<_>>(),
            [9, 6, 3, 0]
        );
        assert_eq!(rev.len(), Some(4));
    }

    #[test]
    fn repr_requotes_strings_and_keeps_float_marker() {
        let v = Value::list(vec![Value::str("a\"b"), Value::Float(2.0)]);
        assert_eq!(v.repr(), r#"["a\"b", 2.0]"#);
    }
}
