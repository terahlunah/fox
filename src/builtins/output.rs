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
        lift: false,
        sig: r#"print(x: any) → any"#,
        doc: r#"Writes `x` to stdout, newline-terminated (strings raw, other values as literals); a function is an error. Returns `x`, so it can sit in the middle of a chain; `@ x` prints the same way as a statement."#,
        example: r#""hi".print.len  # 2"#,
        f: print,
    },
    Builtin {
        name: "dbg",
        params: "x",
        arity: 1,
        lift: false,
        sig: r#"dbg(x: any) → any"#,
        doc: r#"Writes `[line N] x` (as a literal) to stderr and returns `x`, so it can sit in the middle of a chain."#,
        example: r#"[1, 2].dbg.len  # 2"#,
        f: dbg,
    },
    Builtin {
        name: "memo",
        params: "f",
        arity: 1,
        lift: false,
        sig: r#"memo(f: fn) → fn"#,
        doc: r#"A function that caches results by its argument list. Recursion through the global name hits the cache."#,
        example: r#"fib = memo({n: n < 2 ? n : fib(n-1) + fib(n-2)}); fib(50)  # 12586269025"#,
        f: memo,
    },
];

fn print(it: &mut Interp, c: &Ctx, a: Vec<Value>) -> R {
    it.print(&a[0], c.arg_span(0))?;
    Ok(a[0].clone())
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
