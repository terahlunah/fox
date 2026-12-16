//! Lowers the resolved tree to Rust closures. This module is the only `match` over `ExprKind`: it
//! owns evaluation order and control flow, and every arm evaluates its children, then calls one
//! value-level helper of `eval.rs`, which owns the name rules, calls and every diagnostic.
//!
//! Closures own what they need (spans, names, `Var`s, `Rc<LambdaDef>`) and never refer to the
//! tree. Whether the code is the script's own (`main`) or a lambda's is known when compiling.
//! A specialization may only handle the case that cannot fail and falls into the shared helper,
//! which alone builds the diagnostics.

use std::{cell::OnceCell, fmt, rc::Rc};

use crate::{
    ast::*,
    diag::Span,
    eval::{
        Flow, Frame, IndexAssign, Interp, R, binary_values, index_value, iter_items, make_closure,
        negate_value, no_arm, op_diag, range_value, truth,
    },
    ops,
    value::{Dict, VSet, Value},
};

pub type Code = Box<dyn Fn(&mut Interp, &mut Frame) -> R>;

/// `$code` with the const `$c` set to whether the variable may be in a cell (not `$plain`), so a
/// plain variable gets the name helpers without cell checks (`eval::Frame`).
macro_rules! by_cells {
    ($plain:expr, $c:ident => $code:expr) => {
        if $plain {
            const $c: bool = false;
            $code
        } else {
            const $c: bool = true;
            $code
        }
    };
}
/// A condition: its truth value, with the "not a truth value" error already built.
type Cond = Box<dyn Fn(&mut Interp, &mut Frame) -> Result<bool, Flow>>;
type Check = Box<dyn Fn(&mut Interp, &mut Frame) -> R<()>>;

/// The compiled body of a lambda, filled on its first call.
#[derive(Default)]
pub struct CodeCell(OnceCell<Code>);

impl CodeCell {
    pub fn get(&self, def: &LambdaDef) -> &Code {
        self.0.get_or_init(|| body(def))
    }
}

impl fmt::Debug for CodeCell {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("<code>")
    }
}

/// The statements of the script; names outside its blocks are globals.
pub fn program(prog: &Program) -> Vec<Code> {
    let c = Compiler {
        main: true,
        shared: &prog.frame.shared,
    };
    prog.stmts.iter().map(|s| c.expr(s)).collect()
}

/// A lambda's body: its last statement's value. Its root scope is not cleared (the frame is dropped).
fn body(def: &LambdaDef) -> Code {
    let c = Compiler {
        main: false,
        shared: &def.frame.shared,
    };
    let stmts: Vec<Code> = def.body.stmts.iter().map(|s| c.expr(s)).collect();
    Box::new(move |it, f| {
        let mut last = Value::Nil;
        for s in &stmts {
            last = s(it, f)?;
        }
        Ok(last)
    })
}

struct Compiler<'a> {
    /// Compiling the script itself, not a lambda.
    main: bool,
    /// `FrameInfo::shared` of the function being compiled.
    shared: &'a [bool],
}

impl Compiler<'_> {
    /// No slot of `var` may be shared with an anonymous lambda.
    fn plain(&self, var: &Var) -> bool {
        self.shared.is_empty() || var.0.iter().all(|&s| !self.shared[s as usize])
    }

    fn plain_pattern(&self, p: &Pattern) -> bool {
        match p {
            Pattern::Name(_, var, _) => self.plain(var),
            Pattern::Wild(_) | Pattern::Lit(..) | Pattern::Same(..) => true,
            Pattern::List(ps, _) => ps.iter().all(|p| self.plain_pattern(p)),
        }
    }

    fn expr(&self, e: &Expr) -> Code {
        let span = e.span;
        match &e.kind {
            ExprKind::Nil => Box::new(|_, _| Ok(Value::Nil)),
            ExprKind::Bool(b) => {
                let b = *b;
                Box::new(move |_, _| Ok(Value::Bool(b)))
            }
            ExprKind::Int(n) => {
                let n = *n;
                Box::new(move |_, _| Ok(Value::Int(n)))
            }
            ExprKind::Big(n) => {
                let n = n.clone();
                Box::new(move |_, _| Ok(Value::Big(n.clone())))
            }
            ExprKind::Float(n) => {
                let n = *n;
                Box::new(move |_, _| Ok(Value::Float(n)))
            }
            ExprKind::Str(pieces) => self.string(pieces),
            ExprKind::Name(n, var) => name(n, var, span, self.plain(var)),
            ExprKind::Input => Box::new(|it, _| Ok(it.input.clone())),
            // Points (2-3 small ints) are built on the stack: no heap `Vec` unless it is a list.
            ExprKind::List(items) if matches!(items.len(), 2 | 3) => {
                let items = self.exprs(items);
                Box::new(move |it, f| {
                    let mut buf = [Value::Nil, Value::Nil, Value::Nil];
                    for (slot, i) in buf.iter_mut().zip(&items) {
                        *slot = i(it, f)?;
                    }
                    Ok(Value::list_from_slice(&buf[..items.len()]))
                })
            }
            ExprKind::List(items) => {
                let items = self.exprs(items);
                Box::new(move |it, f| {
                    let mut out = Vec::with_capacity(items.len());
                    for i in &items {
                        out.push(i(it, f)?);
                    }
                    Ok(Value::list(out))
                })
            }
            ExprKind::Set(items) => {
                let items = self.exprs(items);
                Box::new(move |it, f| {
                    let mut out = VSet::with_capacity_and_hasher(items.len(), Default::default());
                    for i in &items {
                        out.insert(i(it, f)?);
                    }
                    Ok(Value::Set(Rc::new(out)))
                })
            }
            ExprKind::Dict { entries, default } => {
                let entries: Vec<(Code, Code)> = entries
                    .iter()
                    .map(|(k, v)| (self.expr(k), self.expr(v)))
                    .collect();
                let default = default.as_deref().map(|d| self.expr(d));
                Box::new(move |it, f| {
                    let mut d = Dict::default();
                    for (k, v) in &entries {
                        let k = k(it, f)?;
                        let v = v(it, f)?;
                        d.map.insert(k, v);
                    }
                    if let Some(def) = &default {
                        d.default = Some(def(it, f)?);
                    }
                    Ok(Value::Dict(Rc::new(d)))
                })
            }
            ExprKind::Unary(op, x) => {
                let (xs, c) = (x.span, self.expr(x));
                match op {
                    UnOp::Not => Box::new(move |it, f| {
                        let v = c(it, f)?;
                        Ok(Value::Bool(!truth(&v, xs)?))
                    }),
                    UnOp::Neg => Box::new(move |it, f| negate_value(&c(it, f)?, span)),
                }
            }
            ExprKind::Binary {
                op,
                lhs,
                rhs,
                op_span,
            } => self.binary(*op, lhs, rhs, *op_span),
            ExprKind::Ternary(c, a, b) => {
                let (c, a, b) = (self.cond(c, c.span), self.expr(a), self.expr(b));
                Box::new(move |it, f| if c(it, f)? { a(it, f) } else { b(it, f) })
            }
            ExprKind::Range {
                start,
                end,
                inclusive,
            } => {
                let inclusive = *inclusive;
                let start_span = start.span;
                let end_span = end.as_ref().map_or(span, |x| x.span);
                let start = self.expr(start);
                let end = end.as_deref().map(|x| self.expr(x));
                Box::new(move |it, f| {
                    let s = start(it, f)?;
                    let en = match &end {
                        Some(x) => Some(x(it, f)?),
                        None => None,
                    };
                    range_value(s, en, inclusive, span, start_span, end_span)
                })
            }
            ExprKind::Call { callee, args } => {
                let name = match &callee.kind {
                    ExprKind::Name(n, _) => Some(n.clone()),
                    _ => None,
                };
                let spans: Box<[Span]> = args.iter().map(|a| a.span).collect();
                let callee = self.expr(callee);
                let args = self.exprs(args);
                Box::new(move |it, f| {
                    let fv = callee(it, f)?;
                    let mut vals = Vec::with_capacity(args.len());
                    for a in &args {
                        vals.push(a(it, f)?);
                    }
                    it.call_site(&fv, vals, span, &spans, name.as_deref())
                })
            }
            ExprKind::Index { base, index } => {
                let (bs, is) = (base.span, index.span);
                let (b, i) = (self.expr(base), self.expr(index));
                Box::new(move |it, f| {
                    let b = b(it, f)?;
                    let i = i(it, f)?;
                    index_value(&b, &i, bs, is)
                })
            }
            ExprKind::Lambda(def) => {
                let def = def.clone();
                Box::new(move |_, f| Ok(make_closure(&def, f)))
            }
            ExprKind::If { cond, then, els } => {
                let c = self.cond(cond, cond.span);
                let then = self.block(then);
                let els = els.as_deref().map(|e| self.expr(e));
                Box::new(move |it, f| {
                    if c(it, f)? {
                        then(it, f)
                    } else if let Some(e) = &els {
                        e(it, f)
                    } else {
                        Ok(Value::Nil)
                    }
                })
            }
            ExprKind::Block(b) => self.block(b),
            ExprKind::Match { subject, arms } => {
                let (ss, subject) = (subject.span, self.expr(subject));
                let arms: Vec<_> = arms
                    .iter()
                    .map(|a| (a.pat.clone(), a.scope.clone(), self.block(&a.body)))
                    .collect();
                Box::new(move |it, f| {
                    let v = subject(it, f)?;
                    for (pat, scope, body) in &arms {
                        if f.matches(pat, &v) {
                            let r = body(it, f);
                            f.clear(scope);
                            return r;
                        }
                        f.clear(scope);
                    }
                    Err(no_arm(&v, ss))
                })
            }
            ExprKind::While { cond, body } => {
                let c = self.cond(cond, cond.span);
                let body = self.block(body);
                Box::new(move |it, f| {
                    while c(it, f)? {
                        match body(it, f) {
                            Ok(_) | Err(Flow::Continue) => {}
                            Err(Flow::Break) => break,
                            Err(e) => return Err(e),
                        }
                    }
                    Ok(Value::Nil)
                })
            }
            ExprKind::For {
                pat,
                iter,
                body,
                scope,
            } => {
                let (pat, scope) = (pat.clone(), scope.clone());
                let (is, iter) = (iter.span, self.expr(iter));
                let body = self.block(body);
                Box::new(move |it, f| {
                    let v = iter(it, f)?;
                    for item in iter_items(&v, is)? {
                        let r = it
                            .bind::<false>(&pat, item, f, false)
                            .and_then(|_| body(it, f));
                        f.clear(&scope);
                        match r {
                            Ok(_) | Err(Flow::Continue) => {}
                            Err(Flow::Break) => break,
                            Err(e) => return Err(e),
                        }
                    }
                    Ok(Value::Nil)
                })
            }
            ExprKind::Break => Box::new(|_, _| Err(Flow::Break)),
            ExprKind::Continue => Box::new(|_, _| Err(Flow::Continue)),
            ExprKind::Ret(None) => Box::new(|_, _| Err(Flow::Ret(Box::new(Value::Nil)))),
            ExprKind::Ret(Some(x)) => {
                let c = self.expr(x);
                Box::new(move |it, f| Err(Flow::Ret(Box::new(c(it, f)?))))
            }
            ExprKind::Print(x) => {
                let (xs, c) = (x.span, self.shown(x));
                Box::new(move |it, f| {
                    let v = c(it, f)?;
                    it.print(&v, xs)?;
                    Ok(Value::Nil)
                })
            }
            ExprKind::Dbg(x) => {
                let c = self.shown(x);
                Box::new(move |it, f| {
                    let v = c(it, f)?;
                    it.dbg_value(&v, span);
                    Ok(Value::Nil)
                })
            }
            ExprKind::Check(x) => self.check(x),
            ExprKind::Assign { target, op, value } => self.assign(span, target, *op, value, false),
        }
    }

    fn exprs(&self, es: &[Expr]) -> Vec<Code> {
        es.iter().map(|e| self.expr(e)).collect()
    }

    fn string(&self, pieces: &[StrPiece]) -> Code {
        enum Piece {
            Lit(String),
            Expr(Code),
        }
        let pieces: Vec<Piece> = pieces
            .iter()
            .map(|p| match p {
                StrPiece::Lit(l) => Piece::Lit(l.clone()),
                StrPiece::Expr(e) => Piece::Expr(self.expr(e)),
            })
            .collect();
        Box::new(move |it, f| {
            let mut s = String::new();
            for p in &pieces {
                match p {
                    Piece::Lit(l) => s.push_str(l),
                    Piece::Expr(c) => c(it, f)?.write_display(&mut s),
                }
            }
            Ok(Value::str(s))
        })
    }

    /// A `{...}` block: its scope is cleared on every exit, `break`, `continue` and errors included.
    fn block(&self, b: &Block) -> Code {
        let stmts = self.exprs(&b.stmts);
        let scope = b.scope.clone();
        Box::new(move |it, f| {
            let mut last = Value::Nil;
            for s in &stmts {
                match s(it, f) {
                    Ok(v) => last = v,
                    Err(e) => {
                        f.clear(&scope);
                        return Err(e);
                    }
                }
            }
            f.clear(&scope);
            Ok(last)
        })
    }

    fn binary(&self, op: BinOp, lhs: &Expr, rhs: &Expr, op_span: Span) -> Code {
        let l = self.expr(lhs);
        let ls = lhs.span;
        match op {
            BinOp::And => {
                let r = self.expr(rhs);
                return Box::new(move |it, f| {
                    let l = l(it, f)?;
                    if truth(&l, ls)? { r(it, f) } else { Ok(l) }
                });
            }
            BinOp::Or => {
                let r = self.expr(rhs);
                return Box::new(move |it, f| {
                    let l = l(it, f)?;
                    if truth(&l, ls)? { Ok(l) } else { r(it, f) }
                });
            }
            BinOp::Coalesce => {
                let r = self.expr(rhs);
                return Box::new(move |it, f| {
                    let l = l(it, f)?;
                    if matches!(l, Value::Nil) {
                        r(it, f)
                    } else {
                        Ok(l)
                    }
                });
            }
            _ => {}
        }
        let sp = Spans {
            l: ls,
            r: rhs.span,
            op: op_span,
        };
        // One closure per integer operator, with the `i64` case inline; a constant integer
        // right operand skips its call.
        macro_rules! int_op {
            ($fast:expr) => {
                match &rhs.kind {
                    ExprKind::Int(k) => with_const(op, $fast, l, *k, sp),
                    _ => with_operands(op, $fast, l, self.expr(rhs), sp),
                }
            };
        }
        match op {
            BinOp::Add => int_op!(|a: i64, b: i64| Some(Value::Int(a.checked_add(b)?))),
            BinOp::Sub => int_op!(|a: i64, b: i64| Some(Value::Int(a.checked_sub(b)?))),
            BinOp::Mul => int_op!(|a: i64, b: i64| Some(Value::Int(a.checked_mul(b)?))),
            BinOp::Lt => int_op!(|a: i64, b: i64| Some(Value::Bool(a < b))),
            BinOp::Le => int_op!(|a: i64, b: i64| Some(Value::Bool(a <= b))),
            BinOp::Gt => int_op!(|a: i64, b: i64| Some(Value::Bool(a > b))),
            BinOp::Ge => int_op!(|a: i64, b: i64| Some(Value::Bool(a >= b))),
            BinOp::Eq => int_op!(|a: i64, b: i64| Some(Value::Bool(a == b))),
            BinOp::Ne => int_op!(|a: i64, b: i64| Some(Value::Bool(a != b))),
            _ => {
                let r = self.expr(rhs);
                Box::new(move |it, f| {
                    let a = l(it, f)?;
                    let b = r(it, f)?;
                    binary_values(op, &a, &b, sp.l, sp.r, sp.op)
                })
            }
        }
    }

    /// `e` as a condition; a function value is "not a truth value" at `span` (the span of the
    /// whole condition, as `and`/`or` hand their result on). Integer comparisons give their
    /// `bool` without building a `Value::Bool`.
    fn cond(&self, e: &Expr, span: Span) -> Cond {
        match &e.kind {
            ExprKind::Binary {
                op: op @ (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne),
                lhs,
                rhs,
                op_span,
            } => {
                let op = *op;
                let sp = Spans {
                    l: lhs.span,
                    r: rhs.span,
                    op: *op_span,
                };
                let l = self.expr(lhs);
                macro_rules! int_cmp {
                    ($fast:expr) => {
                        match &rhs.kind {
                            ExprKind::Int(k) => cond_const(op, $fast, l, *k, sp, span),
                            _ => cond_operands(op, $fast, l, self.expr(rhs), sp, span),
                        }
                    };
                }
                match op {
                    BinOp::Lt => int_cmp!(|a: i64, b: i64| a < b),
                    BinOp::Le => int_cmp!(|a: i64, b: i64| a <= b),
                    BinOp::Gt => int_cmp!(|a: i64, b: i64| a > b),
                    BinOp::Ge => int_cmp!(|a: i64, b: i64| a >= b),
                    BinOp::Eq => int_cmp!(|a: i64, b: i64| a == b),
                    _ => int_cmp!(|a: i64, b: i64| a != b),
                }
            }
            ExprKind::Binary {
                op: BinOp::And,
                lhs,
                rhs,
                ..
            } => {
                let (ls, l, r) = (lhs.span, self.expr(lhs), self.cond(rhs, span));
                Box::new(move |it, f| {
                    let l = l(it, f)?;
                    if truth(&l, ls)? { r(it, f) } else { Ok(false) }
                })
            }
            ExprKind::Binary {
                op: BinOp::Or,
                lhs,
                rhs,
                ..
            } => {
                let (ls, l, r) = (lhs.span, self.expr(lhs), self.cond(rhs, span));
                Box::new(move |it, f| {
                    let l = l(it, f)?;
                    if truth(&l, ls)? { Ok(true) } else { r(it, f) }
                })
            }
            ExprKind::Unary(UnOp::Not, x) => {
                let c = self.cond(x, x.span);
                Box::new(move |it, f| Ok(!c(it, f)?))
            }
            _ => {
                let c = self.expr(e);
                Box::new(move |it, f| truth(&c(it, f)?, span))
            }
        }
    }

    /// `x` as `@`/`@@` show it: an assignment gives the value it stored (the whole right side
    /// for a pattern), anything else its own value.
    fn shown(&self, x: &Expr) -> Code {
        match &x.kind {
            ExprKind::Assign { target, op, value } => self.assign(x.span, target, *op, value, true),
            _ => self.expr(x),
        }
    }

    /// `? x`: a comparison is evaluated here so each operand is computed once and the failure can
    /// show its value; an expression that errors counts as a failed check.
    fn check(&self, x: &Expr) -> Code {
        let span = x.span;
        let run: Check = match &x.kind {
            ExprKind::Binary {
                op:
                    op @ (BinOp::Eq
                    | BinOp::Ne
                    | BinOp::Lt
                    | BinOp::Le
                    | BinOp::Gt
                    | BinOp::Ge
                    | BinOp::In
                    | BinOp::NotIn),
                lhs,
                rhs,
                op_span,
            } => {
                let (op, ls, rs, os) = (*op, lhs.span, rhs.span, *op_span);
                let (l, r) = (self.expr(lhs), self.expr(rhs));
                Box::new(move |it, f| {
                    let a = l(it, f)?;
                    let b = r(it, f)?;
                    let v = ops::binary(op, &a, &b)
                        .map_err(|er| op_diag(op, er, &a, &b, ls, rs, os))?;
                    it.check_report(span, Some(((ls, a), (rs, b))), v)
                })
            }
            _ => {
                let c = self.expr(x);
                Box::new(move |it, f| {
                    let v = c(it, f)?;
                    it.check_report(span, None, v)
                })
            }
        };
        Box::new(move |it, f| {
            it.checks.run += 1;
            let r = run(it, f);
            if matches!(r, Err(Flow::Err(_))) {
                it.checks.failed += 1;
            }
            r?;
            Ok(Value::Nil)
        })
    }

    /// An assignment gives nil, or with `want` a copy of the stored value (taken only then: a
    /// second reference would defeat the in-place updates).
    fn assign(
        &self,
        site: Span,
        target: &Target,
        op: Option<BinOp>,
        value: &Expr,
        want: bool,
    ) -> Code {
        let value_span = value.span;
        if let (Target::Pattern(Pattern::Name(n, var, name_span)), Some(BinOp::BitOr)) =
            (target, op)
            && let ExprKind::List(items) | ExprKind::Set(items) = &value.kind
        {
            let set = matches!(value.kind, ExprKind::Set(_));
            let items = self.exprs(items);
            let (n, var) = (n.clone(), var.clone());
            let spans = [site, *name_span, value_span];
            return by_cells!(self.plain(&var), C => Box::new(move |it, f| {
                let mut vals = Vec::with_capacity(items.len());
                for i in &items {
                    vals.push(i(it, f)?);
                }
                it.extend_name::<C>(f, (&n, &var), vals, set, spans, want)
            }));
        }
        let rhs = self.expr(value);
        match (target, op) {
            (Target::Pattern(Pattern::Name(n, var, name_span)), Some(op)) => {
                let (n, var) = (n.clone(), var.clone());
                let spans = [site, *name_span, value_span];
                by_cells!(self.plain(&var), C => Box::new(move |it, f| {
                    let rhs = rhs(it, f)?;
                    it.assign_compound::<C>(f, (&n, &var), op, rhs, spans, want)
                }))
            }
            // In a lambda a one-slot name rebinds its slot; only the first assignment of a call
            // (slot still unassigned, or the variable is in a cell) checks for a global to write
            // instead.
            (Target::Pattern(Pattern::Name(n, var, _)), None) if !self.main && var.0.len() == 1 => {
                let (n, var) = (n.clone(), var.clone());
                let slot = var.0[0] as usize;
                by_cells!(self.plain(&var), C => Box::new(move |it, f| {
                    let v = rhs(it, f)?;
                    let shown = if want { v.clone() } else { Value::Nil };
                    if f.slots[slot].is_some() {
                        f.slots[slot] = Some(v);
                    } else {
                        it.assign_name::<C>(f, &n, &var, v);
                    }
                    Ok(shown)
                }))
            }
            (Target::Pattern(p), _) => {
                let p = p.clone();
                by_cells!(self.plain_pattern(&p), C => Box::new(move |it, f| {
                    let v = rhs(it, f)?;
                    let shown = if want { v.clone() } else { Value::Nil };
                    it.bind::<C>(&p, v, f, true)?;
                    Ok(shown)
                }))
            }
            (
                Target::Index {
                    name,
                    var,
                    name_span,
                    indices,
                },
                op,
            ) => {
                let (name, var, name_span) = (name.clone(), var.clone(), *name_span);
                let idx_spans: Box<[Span]> = indices.iter().map(|i| i.span).collect();
                let indices = self.exprs(indices);
                by_cells!(self.plain(&var), C => Box::new(move |it, f| {
                    let rhs = rhs(it, f)?;
                    let mut idxs = Vec::with_capacity(indices.len());
                    for i in &indices {
                        idxs.push(i(it, f)?);
                    }
                    let at = IndexAssign {
                        name: &name,
                        var: &var,
                        name_span,
                        idx_spans: &idx_spans,
                        op,
                        value_span,
                        site,
                    };
                    it.assign_index::<C>(f, &at, idxs, rhs, want)
                }))
            }
        }
    }
}

/// A name read, by how many frame slots may hold it; the order is always frame, global, builtin.
/// A variable shared with an anonymous lambda (not `plain`) may be in a cell instead of its slot.
fn name(n: &Name, var: &Var, span: Span, plain: bool) -> Code {
    let n = n.clone();
    match var.0.len() {
        0 => Box::new(move |it, f| it.lookup_outer(&n, span, f)),
        1 if plain => {
            let slot = var.0[0] as usize;
            Box::new(move |it, f| match &f.slots[slot] {
                Some(v) => Ok(v.clone()),
                None => it.lookup_outer(&n, span, f),
            })
        }
        _ => {
            let var = var.clone();
            by_cells!(plain, C => Box::new(move |it, f| it.lookup::<C>(&n, &var, span, f)))
        }
    }
}

/// A comparison as a condition, where `fast` compares two integers.
fn cond_operands<F>(op: BinOp, fast: F, l: Code, r: Code, sp: Spans, span: Span) -> Cond
where
    F: Fn(i64, i64) -> bool + 'static,
{
    Box::new(move |it, f| {
        let a = l(it, f)?;
        let b = r(it, f)?;
        if let (Value::Int(x), Value::Int(y)) = (&a, &b) {
            return Ok(fast(*x, *y));
        }
        truth(&binary_values(op, &a, &b, sp.l, sp.r, sp.op)?, span)
    })
}

/// Like `cond_operands` for a constant integer right operand.
fn cond_const<F>(op: BinOp, fast: F, l: Code, k: i64, sp: Spans, span: Span) -> Cond
where
    F: Fn(i64, i64) -> bool + 'static,
{
    Box::new(move |it, f| {
        let a = l(it, f)?;
        if let Value::Int(x) = &a {
            return Ok(fast(*x, k));
        }
        truth(
            &binary_values(op, &a, &Value::Int(k), sp.l, sp.r, sp.op)?,
            span,
        )
    })
}

/// The spans of a binary expression, for its diagnostics.
#[derive(Clone, Copy)]
struct Spans {
    l: Span,
    r: Span,
    op: Span,
}

/// `l op r` where `fast` handles two integers when it cannot fail; anything else is
/// `binary_values`.
fn with_operands<F>(op: BinOp, fast: F, l: Code, r: Code, sp: Spans) -> Code
where
    F: Fn(i64, i64) -> Option<Value> + 'static,
{
    Box::new(move |it, f| {
        let a = l(it, f)?;
        let b = r(it, f)?;
        if let (Value::Int(x), Value::Int(y)) = (&a, &b)
            && let Some(v) = fast(*x, *y)
        {
            return Ok(v);
        }
        binary_values(op, &a, &b, sp.l, sp.r, sp.op)
    })
}

/// Like `with_operands` for a constant integer right operand.
fn with_const<F>(op: BinOp, fast: F, l: Code, k: i64, sp: Spans) -> Code
where
    F: Fn(i64, i64) -> Option<Value> + 'static,
{
    Box::new(move |it, f| {
        let a = l(it, f)?;
        if let Value::Int(x) = &a
            && let Some(v) = fast(*x, k)
        {
            return Ok(v);
        }
        binary_values(op, &a, &Value::Int(k), sp.l, sp.r, sp.op)
    })
}
