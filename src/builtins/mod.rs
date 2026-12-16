//! Builtin functions, one module per group. Every builtin is a plain function value, so
//! `f(x, ...)` and `x.f(...)` are the same call.

mod combinatorics;
mod conversions;
mod dicts;
pub mod docs;
mod graphs;
mod grids;
mod grouping;
mod math;
mod output;
mod parsing;
mod sequences;
mod strings;

use std::rc::Rc;

use crate::{
    ast::BinOp,
    diag::{Diag, Span},
    eval::{CallInfo, Flow, Interp, R},
    ops::OpErr,
    value::{Dict, ValIter, Value},
};

pub type BuiltinFn = fn(&mut Interp, &Ctx, Vec<Value>) -> R;

pub struct Builtin {
    pub name: &'static str,
    /// Parameter names for usage hints; the first one is the method receiver. Optional trailing
    /// parameters end in `?` (`sort(xs, f?)`) and arrive as nil when omitted (`Ctx::argc` tells omitted from an explicit nil).
    pub params: &'static str,
    /// The most arguments it takes: the number of `params`.
    pub arity: usize,
    /// When the first argument is a list, the call maps over it (recursively through nested
    /// lists) instead of running `f`. Handled once in `Interp::call`; `f` only sees scalars.
    pub lift: bool,
    /// `name(param: type, ...) → type`, shown by editors; the docs test checks it against
    /// `params` and the type vocabulary. A lifted builtin shows its scalar form.
    pub sig: &'static str,
    pub doc: &'static str,
    /// One line of Fox ending in `# result`; the docs test evaluates it and compares.
    pub example: &'static str,
    pub f: BuiltinFn,
}

impl Builtin {
    pub fn required(&self) -> usize {
        self.arity - self.params.matches('?').count()
    }
}

/// What a builtin knows about its call site, for error spans.
pub struct Ctx<'a> {
    pub name: &'static str,
    pub site: Span,
    pub args: &'a [Span],
    /// Arguments actually passed, before missing optional ones are padded with nil.
    pub argc: usize,
}

impl Ctx<'_> {
    pub fn arg_span(&self, i: usize) -> Span {
        self.args.get(i).copied().unwrap_or(self.site)
    }

    /// The truth value of a predicate's result.
    pub fn truth(&self, v: &Value) -> Result<bool, Flow> {
        v.truth().ok_or_else(|| {
            Diag::new("a function is not a truth value", self.site)
                .primary_text(format!("`{}` predicate returned {}", self.name, v.describe()))
                .hint("the predicate should return a value; check for a `.` lambda nested in another one")
                .into()
        })
    }

    pub fn err(&self, msg: impl Into<String>) -> Flow {
        Diag::new(format!("`{}`: {}", self.name, msg.into()), self.site).into()
    }

    /// Argument `i` has the wrong type or value.
    pub fn arg_err(&self, i: usize, expected: &str, found: &Value) -> Flow {
        self.arg_diag(i, expected, found).into()
    }

    /// Like `arg_err`, but the diagnostic stays open for a hint.
    pub fn arg_diag(&self, i: usize, expected: &str, found: &Value) -> Diag {
        Diag::new(
            format!(
                "`{}` expects {expected}, found {}",
                self.name,
                found.type_name()
            ),
            self.arg_span(i),
        )
        .primary_text(found.describe())
    }

    pub fn op_err(&self, op: BinOp, er: OpErr) -> Flow {
        match er {
            OpErr::Types { ta, tb, hint } => {
                let mut d = Diag::new(
                    format!(
                        "`{}`: cannot apply `{}` to {ta} and {tb}",
                        self.name,
                        op.symbol()
                    ),
                    self.site,
                );
                if let Some(h) = hint {
                    d = d.hint(h);
                }
                d.into()
            }
            OpErr::Other(msg, hint) => {
                let mut d = Diag::new(format!("`{}`: {msg}", self.name), self.site);
                if let Some(h) = hint {
                    d = d.hint(h);
                }
                d.into()
            }
        }
    }
}

/// Builtins grouped by area, in registry order; the area names head the generated spec section.
pub const AREAS: &[(&str, &[Builtin])] = &[
    ("Parsing", parsing::BUILTINS),
    ("Sequences", sequences::BUILTINS),
    ("Dicts", dicts::BUILTINS),
    ("Conversions", conversions::BUILTINS),
    ("Strings", strings::BUILTINS),
    ("Grouping", grouping::BUILTINS),
    ("Math", math::BUILTINS),
    ("Combinatorics", combinatorics::BUILTINS),
    ("Grids", grids::BUILTINS),
    ("Graphs", graphs::BUILTINS),
    ("Output and memo", output::BUILTINS),
];

pub fn all() -> impl Iterator<Item = &'static Builtin> {
    AREAS.iter().flat_map(|(_, bs)| bs.iter())
}

pub fn arity_diag(b: &Builtin, got: usize, info: &CallInfo) -> Diag {
    let count = if b.required() == b.arity {
        format!(
            "{} argument{}",
            b.arity,
            if b.arity == 1 { "" } else { "s" }
        )
    } else {
        format!("{} to {} arguments", b.required(), b.arity)
    };
    let mut hint = format!("usage: `{}({})`", b.name, b.params);
    if let Some((recv, rest)) = b.params.split_once(", ") {
        hint.push_str(&format!(", or `{recv}.{}({rest})`", b.name));
    } else if b.arity == 1 {
        hint.push_str(&format!(", or `{}.{}`", b.params, b.name));
    }
    Diag::new(format!("`{}` takes {count}, got {got}", b.name), info.site)
        .primary_text(format!("called with {got}"))
        .hint(hint)
}

/// Rebuilds the container kind of `src` from kept or reordered elements: a dict (elements are
/// its `[k, v]` pairs, default kept), a set or a str stays what it is; everything else is a list.
pub fn rebuilt(src: &Value, items: Vec<Value>) -> Value {
    match src {
        Value::Dict(d) => {
            let map = items
                .into_iter()
                .filter_map(|p| match p.as_list() {
                    Some(kv) if kv.len() == 2 => Some((kv[0].clone(), kv[1].clone())),
                    _ => None,
                })
                .collect();
            Value::Dict(Rc::new(Dict {
                map,
                default: d.default.clone(),
            }))
        }
        Value::Set(_) => Value::Set(Rc::new(items.into_iter().collect())),
        Value::Str(_) => Value::str(items.iter().map(|v| v.display()).collect::<String>()),
        _ => Value::list(items),
    }
}

// ---- argument helpers ----

pub fn str_arg<'a>(c: &Ctx, args: &'a [Value], i: usize) -> Result<&'a Rc<str>, Flow> {
    match &args[i] {
        Value::Str(s) => Ok(s),
        v => Err(c.arg_err(i, "a str", v)),
    }
}

pub fn int_arg(c: &Ctx, args: &[Value], i: usize) -> Result<i64, Flow> {
    match &args[i] {
        Value::Int(n) => Ok(*n),
        v @ Value::Big(_) => Err(c.arg_err(i, "an integer that fits in 64 bits", v)),
        v => Err(c.arg_err(i, "an integer", v)),
    }
}

pub fn func_arg<'a>(c: &Ctx, args: &'a [Value], i: usize) -> Result<&'a Value, Flow> {
    match &args[i] {
        v @ Value::Func(_) => Ok(v),
        v => Err(c.arg_err(i, "a function", v)),
    }
}

/// A function argument that may be omitted (nil).
pub fn optional_fn<'a>(c: &Ctx, a: &'a [Value], i: usize) -> Result<Option<&'a Value>, Flow> {
    match &a[i] {
        Value::Nil => Ok(None),
        _ => func_arg(c, a, i).map(Some),
    }
}

/// Any iterable; unbounded ranges are fine for builtins that stop early.
pub fn iter_arg(c: &Ctx, args: &[Value], i: usize) -> Result<ValIter, Flow> {
    args[i]
        .iter()
        .ok_or_else(|| c.arg_err(i, "a list, range, set, dict or str", &args[i]))
}

/// Like `iter_arg`, but rejects unbounded ranges for builtins that need every element.
pub fn finite_arg(c: &Ctx, args: &[Value], i: usize) -> Result<ValIter, Flow> {
    if let Value::Range(r) = &args[i]
        && r.end.is_none()
    {
        return Err(Diag::new(
            format!(
                "`{}` needs every element, but the range is unbounded",
                c.name
            ),
            c.arg_span(i),
        )
        .primary_text("unbounded range")
        .hint("limit it first with `take`, or search with `find`, `any` or `all`")
        .into());
    }
    iter_arg(c, args, i)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::all;

    /// The VS Code grammar highlights builtins by name; it must list exactly the registered ones.
    #[test]
    fn vscode_grammar_lists_the_builtins() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/editors/vscode/syntaxes/fox.tmLanguage.json"
        );
        let text = std::fs::read_to_string(path).expect("grammar file");
        let marker = text
            .find("support.function.builtin.fox")
            .expect("builtin scope in the grammar");
        let rest = &text[marker..];
        let (start, end) = (rest.find("(?:").unwrap() + 3, rest.find(")\\\\b").unwrap());
        let in_grammar: BTreeSet<&str> = rest[start..end].split('|').collect();
        let registered: BTreeSet<&str> = all().map(|b| b.name).collect();
        assert_eq!(
            in_grammar, registered,
            "update the builtin regex in editors/vscode/syntaxes/fox.tmLanguage.json"
        );
    }
}
