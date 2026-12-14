//! `print dbg memo`

use std::{cell::RefCell, rc::Rc};

use super::{Builtin, Ctx, func_arg};
use crate::{
    eval::{Interp, R},
    value::{Func, Memo, Value},
};

pub const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "print",
        params: "x",
        arity: 1,
        f: print,
    },
    Builtin {
        name: "dbg",
        params: "x",
        arity: 1,
        f: dbg,
    },
    Builtin {
        name: "memo",
        params: "f",
        arity: 1,
        f: memo,
    },
];

fn print(it: &mut Interp, _: &Ctx, a: Vec<Value>) -> R {
    it.print(&a[0]);
    Ok(Value::Nil)
}

/// Goes to stderr so it never mixes into the script's output; shows the value as a literal.
fn dbg(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    eprintln!("[line {}] {}", it.line_of(c.site.start), a[0].repr());
    Ok(a[0].clone())
}

fn memo(_: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    let f = func_arg(c, &a, 0)?.clone();
    Ok(Value::Func(Rc::new(Func::Memo(Memo {
        f,
        cache: RefCell::new(Default::default()),
    }))))
}
