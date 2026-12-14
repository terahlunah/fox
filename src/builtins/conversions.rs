//! `str num float list set`

use std::rc::Rc;

use super::{Builtin, Ctx, finite_arg};
use crate::{
    eval::{Interp, R},
    value::Value,
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "str",
        params: "x",
        arity: 1,
        f: to_str,
    },
    Builtin {
        name: "num",
        params: "x",
        arity: 1,
        f: to_num,
    },
    Builtin {
        name: "float",
        params: "x",
        arity: 1,
        f: to_float,
    },
    Builtin {
        name: "list",
        params: "xs",
        arity: 1,
        f: to_list,
    },
    Builtin {
        name: "set",
        params: "xs",
        arity: 1,
        f: to_set,
    },
];

fn to_str(_: &mut Interp, _: &Ctx, a: Vec<Value>) -> R {
    Ok(match &a[0] {
        Value::Str(_) => a[0].clone(),
        v => Value::str(v.display()),
    })
}

fn parse_num(s: &str) -> Option<Value> {
    let s = s.trim();
    s.parse::<i64>().map(Value::Int).ok().or_else(|| {
        s.parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .map(Value::Float)
    })
}

fn to_num(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    match &a[0] {
        Value::Int(_) | Value::Float(_) => Ok(a[0].clone()),
        Value::Str(s) => {
            parse_num(s).ok_or_else(|| c.arg_err(0, "a string holding a number", &a[0]))
        }
        v => Err(c.arg_err(0, "a num or a str", v)),
    }
}

fn to_float(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    match &a[0] {
        Value::Int(n) => Ok(Value::Float(*n as f64)),
        Value::Float(_) => Ok(a[0].clone()),
        Value::Str(s) => match parse_num(s) {
            Some(Value::Int(n)) => Ok(Value::Float(n as f64)),
            Some(v) => Ok(v),
            None => Err(c.arg_err(0, "a string holding a number", &a[0])),
        },
        v => Err(c.arg_err(0, "a num or a str", v)),
    }
}

fn to_list(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    if let Value::List(_) = &a[0] {
        return Ok(a[0].clone());
    }
    Ok(Value::list(finite_arg(c, &a, 0)?.collect()))
}

fn to_set(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    if let Value::Set(_) = &a[0] {
        return Ok(a[0].clone());
    }
    Ok(Value::Set(Rc::new(finite_arg(c, &a, 0)?.collect())))
}
