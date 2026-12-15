//! Tree-walking evaluator.
//!
//! Scoping: a function call gets a `Frame` of slots, one per name a scope of that function
//! declares (`resolve.rs`). The script's outermost block lives in `Interp::globals` instead,
//! which is how functions see top-level names at call time.

use std::{io::Write, ops::Range, rc::Rc};

use crate::{
    ast::*,
    builtins::{self, Builtin, Ctx},
    diag::{self, Diag, Span, TraceFrame, closest},
    ops::{self, IndexErr, OpErr},
    value::{Closure, Dict, Func, MemoKey, RangeVal, VSet, Value},
};

/// Deepest nesting of Fox calls before a "recursion too deep" error.
const MAX_DEPTH: usize = 100_000;

pub enum Flow {
    Break,
    Continue,
    Err(Box<Diag>),
}

impl From<Diag> for Flow {
    fn from(d: Diag) -> Flow {
        Flow::Err(Box::new(d))
    }
}

pub type R<T = Value> = Result<T, Flow>;

pub struct Frame {
    /// The slots of `FrameInfo`; `None` is unassigned.
    slots: Vec<Option<Value>>,
    /// The name id held by each slot, for error messages.
    names: Rc<[u32]>,
    /// The script's own frame: names outside its blocks are `Interp::globals`.
    main: bool,
}

impl Frame {
    /// A frame over `slots`, which it resizes to the scope's slot count.
    fn new(info: &FrameInfo, mut slots: Vec<Option<Value>>, main: bool) -> Frame {
        slots.resize(info.slot_names.len(), None);
        Frame {
            slots,
            names: info.slot_names.clone(),
            main,
        }
    }

    /// Unassigns the slots of a scope that is being left.
    fn clear(&mut self, scope: &Range<u32>) {
        self.slots[scope.start as usize..scope.end as usize].fill(None);
    }

    /// The first slot of `var` that holds a value.
    fn find(&self, var: &Var) -> Option<usize> {
        var.0
            .iter()
            .map(|&s| s as usize)
            .find(|&s| self.slots[s].is_some())
    }
}

/// How a call was written, for error messages.
pub struct CallInfo<'a> {
    pub site: Span,
    pub args: &'a [Span],
    pub callee: Option<&'a str>,
    /// The builtin calling a user function back, for traces and parameter-shape hints.
    pub via: Option<&'static str>,
}

pub struct Interp {
    /// Top-level variables by `Name::id`; `None` is unassigned.
    globals: Vec<Option<Value>>,
    /// The builtins in registry order: the values of the ids below `builtins.len()`.
    builtins: Vec<Value>,
    /// Name text by id, for error messages.
    names: Rc<[Name]>,
    input: Value,
    out: Box<dyn Write>,
    src: String,
    /// Script path and color choice for diagnostics that do not stop the run (failed checks).
    report: (String, bool),
    checks: Checks,
    depth: usize,
    /// Emptied slot vectors of finished calls, reused so a call does not allocate its frame.
    frame_pool: Vec<Vec<Option<Value>>>,
}

/// How many `?` checks ran and how many of them failed.
#[derive(Clone, Copy, Default)]
pub struct Checks {
    pub run: u32,
    pub failed: u32,
}

impl Interp {
    pub fn new(input: String, out: Box<dyn Write>) -> Interp {
        let builtins = builtins::all().map(Value::builtin).collect();
        Interp {
            globals: Vec::new(),
            builtins,
            names: Rc::from([]),
            input: Value::str(input),
            out,
            src: String::new(),
            report: (String::new(), false),
            checks: Checks::default(),
            depth: 0,
            frame_pool: Vec::new(),
        }
    }

    /// Runs the script; output happens only through `print`.
    pub fn run(&mut self, prog: &Program) -> Result<(), Box<Diag>> {
        self.names = prog.names.clone();
        self.globals.resize(self.names.len(), None);
        let mut f = Frame::new(&prog.frame, Vec::new(), true);
        for s in &prog.stmts {
            match self.eval(s, &mut f) {
                Ok(_) => {}
                Err(Flow::Err(d)) => return Err(d),
                Err(_) => unreachable!("break/continue outside a loop is rejected by the parser"),
            }
        }
        Ok(())
    }

    pub fn flush(&mut self) {
        let _ = self.out.flush();
    }

    pub fn checks(&self) -> Checks {
        self.checks
    }

    /// Where failed checks render their diagnostics: the script path as shown and whether to color.
    pub fn set_report(&mut self, file: &str, color: bool) {
        self.report = (file.to_string(), color);
    }

    /// The script text, for `dbg` line numbers and the source shown by failed checks.
    pub fn set_source(&mut self, src: &str) {
        self.src = src.to_string();
    }

    /// Writes a value as a line to stdout; `print` goes through here so output stays ordered.
    /// A function is refused: printing one is almost always a misspelled name or a missing call.
    pub fn print(&mut self, v: &Value, span: Span) -> Result<(), Flow> {
        if let Value::Func(f) = v {
            let hint = match &**f {
                Func::Builtin(b) => format!(
                    "`{}` is a builtin function, not a variable; check the name, or call it",
                    b.name
                ),
                _ => "call it to print its result: `f(...)`".to_string(),
            };
            return Err(Diag::new("cannot print a function", span)
                .primary_text(v.describe())
                .hint(hint)
                .into());
        }
        let mut line = String::new();
        v.write_display(&mut line);
        line.push('\n');
        let _ = self.out.write_all(line.as_bytes());
        Ok(())
    }

    /// `@@`: writes `v` to stderr with the line of the statement at `span`.
    pub(crate) fn dbg_value(&self, v: &Value, span: Span) {
        eprintln!("[line {}] {}", self.line_of(span.start), v.repr());
    }

    /// 1-based line of a byte offset in the script.
    pub fn line_of(&self, off: usize) -> usize {
        let off = off.min(self.src.len());
        self.src.as_bytes()[..off]
            .iter()
            .filter(|&&b| b == b'\n')
            .count()
            + 1
    }

    // ---- names ----

    fn lookup(&self, n: &Name, var: &Var, span: Span, f: &Frame) -> R {
        if let Some(i) = f.find(var) {
            return Ok(f.slots[i].clone().unwrap());
        }
        if let Some(v) = &self.globals[n.id as usize] {
            return Ok(v.clone());
        }
        if let Some(v) = self.builtins.get(n.id as usize) {
            return Ok(v.clone());
        }
        Err(self.unknown_name(n, span, f).into())
    }

    fn unknown_name(&self, n: &str, span: Span, f: &Frame) -> Diag {
        let cands = f
            .slots
            .iter()
            .zip(f.names.iter())
            .filter(|(v, _)| v.is_some())
            .map(|(_, k)| &*self.names[*k as usize])
            .chain(
                self.globals
                    .iter()
                    .zip(self.names.iter())
                    .filter(|(g, _)| g.is_some())
                    .map(|(_, n)| &**n),
            )
            .chain(self.names[..self.builtins.len()].iter().map(|n| &**n));
        let mut d = Diag::new(format!("unknown name `{n}`"), span).primary_text("not defined");
        match closest(n, cands) {
            Some(c) => d = d.hint(format!("did you mean `{c}`?")),
            None => d = d.hint("names must be assigned before use; names created inside a `{...}` block or function stay local to it"),
        }
        d
    }

    /// Binds `n` following the scoping rules: rebind a visible name, else create one.
    fn assign_name(&mut self, f: &mut Frame, n: &Name, var: &Var, v: Value) {
        if let Some(i) = f.find(var) {
            f.slots[i] = Some(v);
        } else if f.main && (var.0.is_empty() || self.globals[n.id as usize].is_some()) {
            self.globals[n.id as usize] = Some(v);
        } else {
            f.slots[var.0[0] as usize] = Some(v);
        }
    }

    /// Moves a variable's value out (leaving nil) so in-place updates see a unique `Rc`.
    fn take_var(&mut self, f: &mut Frame, n: &Name, var: &Var) -> Option<Value> {
        if let Some(i) = f.find(var) {
            return f.slots[i]
                .as_mut()
                .map(|v| std::mem::replace(v, Value::Nil));
        }
        if f.main {
            let v = self.globals[n.id as usize].as_mut()?;
            return Some(std::mem::replace(v, Value::Nil));
        }
        self.globals[n.id as usize].clone()
    }

    /// Mutable slot of a variable; in a function, a global is first copied into a local.
    fn var_slot<'a>(&'a mut self, f: &'a mut Frame, n: &Name, var: &Var) -> Option<&'a mut Value> {
        let i = match f.find(var) {
            Some(i) => i,
            None if f.main => return self.globals[n.id as usize].as_mut(),
            None => {
                let v = self.globals[n.id as usize].clone()?;
                let i = var.0[0] as usize;
                f.slots[i] = Some(v);
                i
            }
        };
        f.slots[i].as_mut()
    }

    // ---- expressions ----

    pub fn eval(&mut self, e: &Expr, f: &mut Frame) -> R {
        match &e.kind {
            ExprKind::Nil => Ok(Value::Nil),
            ExprKind::Bool(b) => Ok(Value::Bool(*b)),
            ExprKind::Int(n) => Ok(Value::Int(*n)),
            ExprKind::Big(n) => Ok(Value::Big(n.clone())),
            ExprKind::Float(n) => Ok(Value::Float(*n)),
            ExprKind::Str(pieces) => self.eval_str(pieces, f),
            ExprKind::Name(n, var) => self.lookup(n, var, e.span, f),
            ExprKind::Input => Ok(self.input.clone()),
            // Points (2-3 small ints) are built on the stack: no heap `Vec` unless it is a list.
            ExprKind::List(items) if matches!(items.len(), 2 | 3) => {
                let mut buf = [Value::Nil, Value::Nil, Value::Nil];
                for (slot, i) in buf.iter_mut().zip(items) {
                    *slot = self.eval(i, f)?;
                }
                Ok(Value::list_from_slice(&buf[..items.len()]))
            }
            ExprKind::List(items) => {
                let mut out = Vec::with_capacity(items.len());
                for i in items {
                    out.push(self.eval(i, f)?);
                }
                Ok(Value::list(out))
            }
            ExprKind::Set(items) => {
                let mut out = VSet::with_capacity_and_hasher(items.len(), Default::default());
                for i in items {
                    out.insert(self.eval(i, f)?);
                }
                Ok(Value::Set(Rc::new(out)))
            }
            ExprKind::Dict { entries, default } => self.eval_dict(entries, default.as_deref(), f),
            ExprKind::Unary(op, x) => self.eval_unary(e, *op, x, f),
            ExprKind::Binary {
                op,
                lhs,
                rhs,
                op_span,
            } => self.eval_binary(*op, lhs, rhs, *op_span, f),
            ExprKind::Ternary(c, a, b) => {
                if truth(&self.eval(c, f)?, c.span)? {
                    self.eval(a, f)
                } else {
                    self.eval(b, f)
                }
            }
            ExprKind::Range {
                start,
                end,
                inclusive,
            } => self.eval_range(e, start, end.as_deref(), *inclusive, f),
            ExprKind::Call { callee, args } => self.eval_call(e, callee, args, f),
            ExprKind::Index { base, index } => {
                let b = self.eval(base, f)?;
                let i = self.eval(index, f)?;
                index_value(&b, &i, base.span, index.span)
            }
            ExprKind::Lambda(def) => Ok(make_closure(def, f)),
            ExprKind::If { cond, then, els } => {
                if truth(&self.eval(cond, f)?, cond.span)? {
                    self.eval_block(then, f)
                } else if let Some(e) = els {
                    self.eval(e, f)
                } else {
                    Ok(Value::Nil)
                }
            }
            ExprKind::Block(b) => self.eval_block(b, f),
            ExprKind::While { cond, body } => {
                while truth(&self.eval(cond, f)?, cond.span)? {
                    match self.eval_block(body, f) {
                        Ok(_) | Err(Flow::Continue) => {}
                        Err(Flow::Break) => break,
                        Err(e) => return Err(e),
                    }
                }
                Ok(Value::Nil)
            }
            ExprKind::For {
                pat,
                iter,
                body,
                scope,
            } => self.eval_for(pat, iter, body, scope, f),
            ExprKind::Break => Err(Flow::Break),
            ExprKind::Continue => Err(Flow::Continue),
            ExprKind::Print(x) => {
                let v = self.eval_shown(x, f)?;
                self.print(&v, x.span)?;
                Ok(Value::Nil)
            }
            ExprKind::Dbg(x) => {
                let v = self.eval_shown(x, f)?;
                self.dbg_value(&v, e.span);
                Ok(Value::Nil)
            }
            ExprKind::Check(x) => {
                self.eval_check(x, f)?;
                Ok(Value::Nil)
            }
            ExprKind::Assign { target, op, value } => {
                self.eval_assign(e, target, *op, value, f, false)
            }
        }
    }

    fn eval_block(&mut self, b: &Block, f: &mut Frame) -> R {
        let mut last = Value::Nil;
        for s in &b.stmts {
            match self.eval(s, f) {
                Ok(v) => last = v,
                Err(e) => {
                    f.clear(&b.scope);
                    return Err(e);
                }
            }
        }
        f.clear(&b.scope);
        Ok(last)
    }

    fn eval_str(&mut self, pieces: &[StrPiece], f: &mut Frame) -> R {
        let mut s = String::new();
        for p in pieces {
            match p {
                StrPiece::Lit(l) => s.push_str(l),
                StrPiece::Expr(e) => self.eval(e, f)?.write_display(&mut s),
            }
        }
        Ok(Value::str(s))
    }

    fn eval_dict(&mut self, entries: &[(Expr, Expr)], default: Option<&Expr>, f: &mut Frame) -> R {
        let mut d = Dict::default();
        for (k, v) in entries {
            let k = self.eval(k, f)?;
            let v = self.eval(v, f)?;
            d.map.insert(k, v);
        }
        if let Some(def) = default {
            d.default = Some(self.eval(def, f)?);
        }
        Ok(Value::Dict(Rc::new(d)))
    }

    fn eval_unary(&mut self, e: &Expr, op: UnOp, x: &Expr, f: &mut Frame) -> R {
        let v = self.eval(x, f)?;
        match op {
            UnOp::Not => Ok(Value::Bool(!truth(&v, x.span)?)),
            UnOp::Neg => negate_value(&v, e.span),
        }
    }

    fn eval_binary(
        &mut self,
        op: BinOp,
        lhs: &Expr,
        rhs: &Expr,
        op_span: Span,
        f: &mut Frame,
    ) -> R {
        match op {
            BinOp::And => {
                let l = self.eval(lhs, f)?;
                if truth(&l, lhs.span)? {
                    self.eval(rhs, f)
                } else {
                    Ok(l)
                }
            }
            BinOp::Or => {
                let l = self.eval(lhs, f)?;
                if truth(&l, lhs.span)? {
                    Ok(l)
                } else {
                    self.eval(rhs, f)
                }
            }
            BinOp::Coalesce => {
                let l = self.eval(lhs, f)?;
                if matches!(l, Value::Nil) {
                    self.eval(rhs, f)
                } else {
                    Ok(l)
                }
            }
            _ => {
                let l = self.eval(lhs, f)?;
                let r = self.eval(rhs, f)?;
                binary_values(op, &l, &r, lhs.span, rhs.span, op_span)
            }
        }
    }

    fn eval_range(
        &mut self,
        e: &Expr,
        start: &Expr,
        end: Option<&Expr>,
        inclusive: bool,
        f: &mut Frame,
    ) -> R {
        let s = self.eval(start, f)?;
        let en = match end {
            Some(x) => Some(self.eval(x, f)?),
            None => None,
        };
        let end_span = end.map_or(e.span, |x| x.span);
        range_value(s, en, inclusive, e.span, start.span, end_span)
    }

    fn eval_for(
        &mut self,
        pat: &Pattern,
        iter: &Expr,
        body: &Block,
        scope: &Range<u32>,
        f: &mut Frame,
    ) -> R {
        let it = self.eval(iter, f)?;
        let items = iter_items(&it, iter.span)?;
        for item in items {
            let r = self
                .bind(pat, item, f, false)
                .and_then(|_| self.eval_block(body, f));
            f.clear(scope);
            match r {
                Ok(_) | Err(Flow::Continue) => {}
                Err(Flow::Break) => break,
                Err(e) => return Err(e),
            }
        }
        Ok(Value::Nil)
    }

    /// Matches `v` against a pattern; `assign` rebinds visible names, otherwise names are declared.
    fn bind(&mut self, p: &Pattern, v: Value, f: &mut Frame, assign: bool) -> R<()> {
        match p {
            Pattern::Name(n, var, _) => {
                if assign {
                    self.assign_name(f, n, var, v);
                } else {
                    f.slots[var.0[0] as usize] = Some(v);
                }
                Ok(())
            }
            Pattern::Wild(_) => Ok(()),
            Pattern::List(ps, span) => match v.as_list() {
                Some(l) if l.len() == ps.len() => {
                    for (p, x) in ps.iter().zip(l.iter()) {
                        self.bind(p, x.clone(), f, assign)?;
                    }
                    Ok(())
                }
                _ => Err(Diag::new(
                    format!("pattern `{p}` expects a list of {}", ps.len()),
                    *span,
                )
                .primary_text(format!("{} names", ps.len()))
                .hint(format!("found {}", v.describe()))
                .into()),
            },
        }
    }

    /// Runs `? x`; an expression that errors counts as a failed check as the error unwinds.
    fn eval_check(&mut self, x: &Expr, f: &mut Frame) -> R<()> {
        self.checks.run += 1;
        let r = self.run_check(x, f);
        if matches!(r, Err(Flow::Err(_))) {
            self.checks.failed += 1;
        }
        r
    }

    /// Evaluates `x`. A comparison is evaluated here rather than through `eval` so each operand
    /// is computed once and the failure can show its value.
    fn run_check(&mut self, x: &Expr, f: &mut Frame) -> R<()> {
        let mut operands = None;
        let v = match &x.kind {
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
                let l = self.eval(lhs, f)?;
                let r = self.eval(rhs, f)?;
                let v = ops::binary(*op, &l, &r)
                    .map_err(|er| op_diag(*op, er, &l, &r, lhs.span, rhs.span, *op_span))?;
                operands = Some(((lhs.span, l), (rhs.span, r)));
                v
            }
            _ => self.eval(x, f)?,
        };
        self.check_report(x.span, operands, v)
    }

    /// Reports a falsy check result `v` of the expression at `span`; `operands` are the two sides
    /// of a comparison, shown with their values.
    pub(crate) fn check_report(
        &mut self,
        span: Span,
        operands: Option<((Span, Value), (Span, Value))>,
        v: Value,
    ) -> R<()> {
        if truth(&v, span)? {
            return Ok(());
        }
        self.checks.failed += 1;
        let source = |sp: Span| self.src[sp.start..sp.end].replace('\n', " ");
        let text = source(span);
        let shown = match operands {
            Some(((ls, l), (rs, r))) => {
                [(source(ls), l.preview()), (source(rs), r.preview())].to_vec()
            }
            None => vec![(text.clone(), v.preview())],
        };
        // A literal's value is its source: repeating it adds nothing.
        let rows: Vec<_> = shown.into_iter().filter(|(s, v)| s != v).collect();
        let (file, color) = &self.report;
        let rendered = diag::render_check(
            file,
            diag::line_col(&self.src, span.start),
            &text,
            &rows,
            *color,
        );
        // Keep stdout and stderr in order on a terminal.
        self.flush();
        eprint!("{rendered}");
        Ok(())
    }

    /// The value `@` and `@@` show: an assignment gives the value it stored (the whole right
    /// side for a pattern), anything else its own value.
    fn eval_shown(&mut self, x: &Expr, f: &mut Frame) -> R {
        match &x.kind {
            ExprKind::Assign { target, op, value } => {
                self.eval_assign(x, target, *op, value, f, true)
            }
            _ => self.eval(x, f),
        }
    }

    /// Nil, or with `want` a copy of the stored value (taken only then: a second reference
    /// would defeat the in-place updates).
    fn eval_assign(
        &mut self,
        e: &Expr,
        target: &Target,
        op: Option<BinOp>,
        value: &Expr,
        f: &mut Frame,
        want: bool,
    ) -> R {
        match (target, op) {
            (Target::Pattern(Pattern::Name(n, var, _)), Some(op)) => {
                let rhs = self.eval(value, f)?;
                self.assign_compound(
                    f,
                    (n, var),
                    op,
                    rhs,
                    [e.span, target_span(target), value.span],
                    want,
                )
            }
            (Target::Pattern(p), _) => {
                let v = self.eval(value, f)?;
                let shown = if want { v.clone() } else { Value::Nil };
                self.bind(p, v, f, true)?;
                Ok(shown)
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
                let rhs = self.eval(value, f)?;
                let mut idxs = Vec::with_capacity(indices.len());
                for i in indices {
                    idxs.push(self.eval(i, f)?);
                }
                let spans: Vec<Span> = indices.iter().map(|i| i.span).collect();
                let at = IndexAssign {
                    name,
                    var,
                    name_span: *name_span,
                    idx_spans: &spans,
                    op,
                    value_span: value.span,
                    site: e.span,
                };
                self.assign_index(f, &at, idxs, rhs, want)
            }
        }
    }

    /// `name op= rhs`; `spans` are the statement, the target and the right side. Gives the stored
    /// value when `want`, else nil.
    pub(crate) fn assign_compound(
        &mut self,
        f: &mut Frame,
        (n, var): (&Name, &Var),
        op: BinOp,
        rhs: Value,
        spans: [Span; 3],
        want: bool,
    ) -> R {
        let [site, target, value] = spans;
        let Some(cur) = self.take_var(f, n, var) else {
            return Err(self.unknown_name(n, site, f).into());
        };
        let new = ops::binary_owned(op, cur, &rhs)
            .map_err(|(l, er)| op_diag(op, er, &l, &rhs, target, value, site))?;
        let shown = if want { new.clone() } else { Value::Nil };
        self.assign_name(f, n, var, new);
        Ok(shown)
    }

    /// `name[i][j]... = rhs` or `op=`. Gives the stored value when `want`, else nil.
    pub(crate) fn assign_index(
        &mut self,
        f: &mut Frame,
        at: &IndexAssign,
        idxs: Vec<Value>,
        rhs: Value,
        want: bool,
    ) -> R {
        let IndexAssign {
            name,
            var,
            name_span,
            idx_spans,
            op,
            value_span,
            site,
        } = *at;
        let new = match op {
            None => rhs,
            Some(op) => {
                let mut cur = self.lookup(name, var, name_span, f)?;
                for (n, i) in idxs.iter().enumerate() {
                    let next = ops::index(&cur, i)
                        .map_err(|er| index_diag(er, &cur, i, name_span, idx_spans[n]))?;
                    cur = next;
                }
                // Drop the container's reference to the element so `cur` is
                // unique and `d[k] |= [x]` extends it in place instead of copying.
                if let Some(slot) = self.var_slot(f, name, var) {
                    let _ = ops::assign_index(slot, &idxs, Value::Nil);
                }
                ops::binary_owned(op, cur, &rhs)
                    .map_err(|(l, er)| op_diag(op, er, &l, &rhs, name_span, value_span, site))?
            }
        };
        let Some(slot) = self.var_slot(f, name, var) else {
            return Err(self.unknown_name(name, name_span, f).into());
        };
        let shown = if want { new.clone() } else { Value::Nil };
        if let Err((at, er)) = ops::assign_index(slot, &idxs, new) {
            // Rebuild the container that rejected the index, for the message.
            let mut base = slot.clone();
            for i in &idxs[..at] {
                base = ops::index(&base, i).unwrap_or(Value::Nil);
            }
            let base_span = if at == 0 {
                name_span
            } else {
                idx_spans[at - 1]
            };
            return Err(index_diag(er, &base, &idxs[at], base_span, idx_spans[at]));
        }
        Ok(shown)
    }

    // ---- calls ----

    fn eval_call(&mut self, e: &Expr, callee: &Expr, args: &[Expr], f: &mut Frame) -> R {
        let fv = self.eval(callee, f)?;
        let mut vals = Vec::with_capacity(args.len());
        for a in args {
            vals.push(self.eval(a, f)?);
        }
        let name = match &callee.kind {
            ExprKind::Name(n, _) => Some(&**n),
            _ => None,
        };
        let spans: Vec<Span> = args.iter().map(|a| a.span).collect();
        self.call_site(&fv, vals, e.span, &spans, name)
    }

    /// Calls `fv` as written at `site`; `args` are the argument spans and `callee` the name the
    /// function was called by, for diagnostics.
    pub(crate) fn call_site(
        &mut self,
        fv: &Value,
        vals: Vec<Value>,
        site: Span,
        args: &[Span],
        callee: Option<&str>,
    ) -> R {
        let info = CallInfo {
            site,
            args,
            callee,
            via: None,
        };
        self.call(fv, vals, &info)
    }

    /// Calls a function value from a builtin (map, filter, ...).
    pub fn call_cb(&mut self, fv: &Value, args: Vec<Value>, ctx: &Ctx) -> R {
        let info = CallInfo {
            site: ctx.site,
            args: &[],
            callee: None,
            via: Some(ctx.name),
        };
        self.call(fv, args, &info)
    }

    pub fn call(&mut self, fv: &Value, args: Vec<Value>, info: &CallInfo) -> R {
        let Value::Func(func) = fv else {
            return Err(
                Diag::new(format!("cannot call {}", fv.type_name()), info.site)
                    .primary_text(fv.describe())
                    .hint("only functions can be called; `a.f(b)` is `f(a, b)`")
                    .into(),
            );
        };
        match &**func {
            Func::Builtin(b) => {
                if args.len() < b.required() || args.len() > b.arity {
                    return Err(builtins::arity_diag(b, args.len(), info).into());
                }
                // Builtins index their optional parameters unconditionally; a missing one is nil.
                let argc = args.len();
                let mut args = args;
                args.resize(b.arity, Value::Nil);
                self.call_builtin(b, args, argc, info)
            }
            Func::User(c) => self.call_user(c, args, info),
            Func::Memo(m) => {
                let key = MemoKey::new(args);
                if let Some(v) = m.cache.borrow().get(&key) {
                    return Ok(v.clone());
                }
                // The borrow is released before the call: the body re-enters this cache.
                let v = self.call(&m.f, key.args.clone(), info)?;
                m.cache.borrow_mut().insert(key, v.clone());
                Ok(v)
            }
        }
    }

    /// Runs a builtin whose arity is already checked. A lifted builtin applied to a list maps over
    /// it; every element keeps the original call site, so an error points at the call and its
    /// message shows the offending element.
    fn call_builtin(&mut self, b: &Builtin, args: Vec<Value>, argc: usize, info: &CallInfo) -> R {
        if b.lift
            && let Some(xs) = args[0].as_list()
        {
            let mut out = Vec::with_capacity(xs.len());
            for x in xs.iter() {
                let mut a = Vec::with_capacity(args.len());
                a.push(x.clone());
                a.extend_from_slice(&args[1..]);
                out.push(self.call_builtin(b, a, argc, info)?);
            }
            return Ok(Value::list(out));
        }
        let ctx = Ctx {
            name: b.name,
            site: info.site,
            args: info.args,
            argc,
        };
        (b.f)(self, &ctx, args)
    }

    fn call_user(&mut self, c: &Closure, mut args: Vec<Value>, info: &CallInfo) -> R {
        let def = &c.def;
        let name = def.name.as_deref().or(info.callee);
        let (required, max) = (def.required, def.params.len());
        if args.len() < required || args.len() > max {
            // One list for several parameters: spread it, so pairs flow into `{k, v: ...}`.
            let spread = match args.as_slice() {
                [l] if required >= 2
                    && l.as_list()
                        .is_some_and(|l| (required..=max).contains(&l.len())) =>
                {
                    Some(l.as_list().unwrap().to_vec())
                }
                _ => None,
            };
            match spread {
                Some(items) => args = items,
                None => {
                    let d = self.user_arity_diag(def, name, args.as_slice(), info);
                    return Err(with_callback_shape(d, info.via).into());
                }
            }
        }
        if self.depth >= MAX_DEPTH {
            return Err(Diag::new(
                format!("recursion too deep ({MAX_DEPTH} nested calls)"),
                info.site,
            )
            .hint("check that the recursion reaches a base case; loops avoid the depth limit")
            .into());
        }
        let mut fr = Frame::new(&def.frame, self.frame_pool.pop().unwrap_or_default(), false);
        for (dest, v) in &c.captured {
            fr.slots[*dest as usize] = Some(v.clone());
        }
        self.depth += 1;
        let r = self.run_body(def, args, &mut fr, info.via);
        self.depth -= 1;
        fr.slots.clear();
        self.frame_pool.push(fr.slots);
        r.map_err(|fl| match fl {
            Flow::Err(mut d) => {
                d.trace.push(TraceFrame {
                    name: name.unwrap_or("{lambda}").to_string(),
                    site: info.site,
                    via: info.via,
                });
                Flow::Err(d)
            }
            other => other,
        })
    }

    fn user_arity_diag(
        &self,
        def: &LambdaDef,
        name: Option<&str>,
        args: &[Value],
        info: &CallInfo,
    ) -> Diag {
        let (required, max) = (def.required, def.params.len());
        let who = name
            .map(|n| format!("`{n}`"))
            .unwrap_or_else(|| "this function".into());
        let count = if required == max {
            format!("{max} argument{}", if max == 1 { "" } else { "s" })
        } else {
            format!("{required} to {max} arguments")
        };
        let params: Vec<String> = def
            .params
            .iter()
            .enumerate()
            .map(|(i, p)| format!("{p}{}", if i >= required { "?" } else { "" }))
            .collect();
        let mut d = Diag::new(
            format!("{who} takes {count}, got {}", args.len()),
            info.site,
        )
        .primary_text(format!("called with {}", args.len()))
        .hint(format!("parameters: ({})", params.join(", ")));
        if let [l] = args
            && let Some(l) = l.as_list()
            && required >= 2
        {
            d = d.hint(format!(
                "a single list is spread over the parameters only when its length fits; this one has {} element{}",
                l.len(),
                if l.len() == 1 { "" } else { "s" }
            ));
        }
        // A lambda written inside the call itself would only overlap the primary span.
        if !(info.site.start <= def.span.start && def.span.end <= info.site.end) {
            d = d.label(def.span, "defined here");
        }
        d
    }

    fn run_body(
        &mut self,
        def: &LambdaDef,
        args: Vec<Value>,
        fr: &mut Frame,
        via: Option<&'static str>,
    ) -> R {
        let mut args = args.into_iter();
        for p in &def.params {
            // Only the parameters' own mismatch gets the shape hint, not errors in the body.
            self.bind(p, args.next().unwrap_or(Value::Nil), fr, false)
                .map_err(|fl| match fl {
                    Flow::Err(d) => Flow::Err(Box::new(with_callback_shape(*d, via))),
                    other => other,
                })?;
        }
        let mut last = Value::Nil;
        for s in &def.body.stmts {
            last = self.eval(s, fr)?;
        }
        Ok(last)
    }
}

/// How an indexed assignment was written: the target, its operator and the spans for diagnostics.
#[derive(Clone, Copy)]
pub(crate) struct IndexAssign<'a> {
    pub name: &'a Name,
    pub var: &'a Var,
    pub name_span: Span,
    pub idx_spans: &'a [Span],
    pub op: Option<BinOp>,
    pub value_span: Span,
    pub site: Span,
}

/// `l op r` for a non-short-circuit operator.
#[inline]
pub(crate) fn binary_values(
    op: BinOp,
    l: &Value,
    r: &Value,
    lspan: Span,
    rspan: Span,
    op_span: Span,
) -> R {
    if let (Value::Int(a), Value::Int(b)) = (l, r)
        && let Some(v) = int_binary(op, *a, *b)
    {
        return Ok(v);
    }
    ops::binary(op, l, r).map_err(|er| op_diag(op, er, l, r, lspan, rspan, op_span))
}

pub(crate) fn negate_value(v: &Value, span: Span) -> R {
    ops::negate(v).map_err(|er| match er {
        OpErr::Types { ta, .. } => Diag::new(format!("cannot negate {ta}"), span)
            .primary_text(ta)
            .hint("`-` negates numbers and lists of numbers")
            .into(),
        OpErr::Other(msg, hint) => {
            with_hint(Diag::new(msg, span).primary_text(v.describe()), hint).into()
        }
    })
}

/// A range from evaluated bounds; `site` is the whole range, `start_span`/`end_span` the bounds.
pub(crate) fn range_value(
    s: Value,
    en: Option<Value>,
    inclusive: bool,
    site: Span,
    start_span: Span,
    end_span: Span,
) -> R {
    let bad = |v: &Value, sp: Span| {
        if matches!(v, Value::Big(_)) {
            return Diag::new("range bound does not fit in 64 bits", site).label(sp, v.describe());
        }
        Diag::new("range bounds must be integers", site)
            .label(sp, v.describe())
            .hint("use `.step(n)` for strides, and `/` for integer division")
    };
    let Value::Int(a) = s else {
        return Err(bad(&s, start_span).into());
    };
    let b = match &en {
        None => None,
        Some(Value::Int(b)) => Some(*b),
        Some(v) => return Err(bad(v, end_span).into()),
    };
    Ok(Value::Range(Rc::new(RangeVal {
        start: a,
        end: b,
        inclusive,
        step: 1,
    })))
}

pub(crate) fn index_value(b: &Value, i: &Value, base: Span, index: Span) -> R {
    ops::index(b, i).map_err(|er| index_diag(er, b, i, base, index))
}

/// A function value for a lambda expression, with the captured names copied from the creator.
pub(crate) fn make_closure(def: &Rc<LambdaDef>, f: &Frame) -> Value {
    let captured = def
        .captures
        .iter()
        .filter_map(|(dest, src)| f.find(src).map(|i| (*dest, f.slots[i].clone().unwrap())))
        .collect();
    Value::Func(Rc::new(Func::User(Closure {
        def: def.clone(),
        captured,
    })))
}

/// The items a `for` loop visits.
pub(crate) fn iter_items(it: &Value, span: Span) -> R<crate::value::ValIter> {
    it.iter().ok_or_else(|| {
        Diag::new(format!("cannot iterate over {}", it.type_name()), span)
            .primary_text(it.describe())
            .hint("`for` loops over lists, ranges, sets, dicts (as `[k, v]` pairs) and strings")
            .into()
    })
}

/// `a op b` for the common integer operators; `None` (overflow, any other operator) leaves the
/// result and every error to `ops::binary`.
#[inline]
fn int_binary(op: BinOp, a: i64, b: i64) -> Option<Value> {
    Some(match op {
        BinOp::Add => Value::Int(a.checked_add(b)?),
        BinOp::Sub => Value::Int(a.checked_sub(b)?),
        BinOp::Mul => Value::Int(a.checked_mul(b)?),
        BinOp::Lt => Value::Bool(a < b),
        BinOp::Le => Value::Bool(a <= b),
        BinOp::Gt => Value::Bool(a > b),
        BinOp::Ge => Value::Bool(a >= b),
        BinOp::Eq => Value::Bool(a == b),
        BinOp::Ne => Value::Bool(a != b),
        _ => return None,
    })
}

/// The truth value of a condition; functions have none, which is nearly always a missing call or
/// a `.` lambda nested in another one.
fn truth(v: &Value, span: Span) -> Result<bool, Flow> {
    v.truth().ok_or_else(|| {
        Diag::new("a function is not a truth value", span)
            .primary_text(v.describe())
            .hint("call the function (`f(x)`), or check for a `.` lambda nested by mistake")
            .into()
    })
}

fn target_span(t: &Target) -> Span {
    match t {
        Target::Pattern(p) => p.span(),
        Target::Index { name_span, .. } => *name_span,
    }
}

/// Names how the builtin `via` calls its callback, from the function parameter of its `sig`
/// (`f: (acc, x) → any` gives "`fold` calls its function as `f(acc, x)`"). A pattern or arity
/// mismatch on a callback is usually the wrong parameter order or count.
fn with_callback_shape(d: Diag, via: Option<&'static str>) -> Diag {
    match via.and_then(|b| callback_shape(b).map(|s| (b, s))) {
        Some((b, shape)) => d.hint(format!("`{b}` calls its function as `{shape}`")),
        None => d,
    }
}

/// `f(acc, x)` for the first function-typed parameter of the builtin's `sig`. A `value | x → bool`
/// type contributes its `x → bool` alternative.
fn callback_shape(builtin: &str) -> Option<String> {
    let sig = builtins::all().find(|b| b.name == builtin)?.sig;
    let params = &sig[sig.find('(')? + 1..];
    let mut depth = 0;
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, ch) in params.char_indices() {
        match ch {
            '(' | '[' => depth += 1,
            ')' | ']' if depth == 0 => {
                parts.push(&params[start..i]);
                break;
            }
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&params[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.into_iter().find_map(|p| {
        let (name, ty) = p.split_once(':')?;
        let alt = ty.split(" | ").find(|a| a.contains('→'))?;
        let args = alt.split('→').next()?.trim();
        let args = args.trim_start_matches('(').trim_end_matches(')');
        Some(format!("{}({args})", name.trim().trim_end_matches('?')))
    })
}

fn with_hint(d: Diag, hint: Option<String>) -> Diag {
    match hint {
        Some(h) => d.hint(h),
        None => d,
    }
}

fn op_diag(
    op: BinOp,
    er: OpErr,
    l: &Value,
    r: &Value,
    lspan: Span,
    rspan: Span,
    op_span: Span,
) -> Flow {
    let d = match er {
        OpErr::Types { ta, tb, hint } => {
            let msg = match op {
                BinOp::Add => format!("cannot add {ta} and {tb}"),
                BinOp::Sub => format!("cannot subtract {tb} from {ta}"),
                BinOp::Mul => format!("cannot multiply {ta} and {tb}"),
                BinOp::Div | BinOp::FDiv => format!("cannot divide {ta} by {tb}"),
                BinOp::Rem => format!("cannot take the remainder of {ta} and {tb}"),
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    format!("cannot compare {ta} and {tb}")
                }
                BinOp::In | BinOp::NotIn => format!("cannot check whether {ta} is in {tb}"),
                _ => format!("cannot apply `{}` to {ta} and {tb}", op.symbol()),
            };
            with_hint(
                Diag::new(msg, op_span)
                    .label(lspan, l.type_name())
                    .label(rspan, r.type_name()),
                hint,
            )
        }
        OpErr::Other(msg, hint) => with_hint(
            Diag::new(msg, op_span)
                .label(lspan, l.describe())
                .label(rspan, r.describe()),
            hint,
        ),
    };
    d.into()
}

fn index_diag(er: IndexErr, b: &Value, i: &Value, base: Span, index: Span) -> Flow {
    let d = match er {
        IndexErr::OutOfBounds { index: n, len } => Diag::new(
            format!("index {n} out of bounds for {} of length {len}", b.type_name()),
            index,
        )
        .primary_text(format!("index {n}"))
        .label(base, format!("{} of {len}", b.type_name()))
        .hint("negative indices count from the end: `xs[-1]` is the last element"),
        IndexErr::MissingKey => Diag::new(format!("key {} not found in dict", i.preview()), index)
            .primary_text("missing key")
            .label(base, b.describe())
            .hint(if matches!(i, Value::Range(_)) {
                "a range index on a dict is a key lookup; `take(n)` gives the first entries and `take(-n)` the last"
            } else {
                "this dict has no default: `d.get(k)` returns nil for a missing key, and `[:0]` makes a dict that reads missing keys as 0"
            }),
        IndexErr::FromEnd => Diag::new("cannot count from the end of an unbounded range", index)
            .primary_text("negative bound")
            .label(base, b.describe())
            .hint("slice with non-negative bounds, or bound the range first"),
        IndexErr::NotIndexable => Diag::new(format!("cannot index {}", b.type_name()), base)
            .primary_text(b.describe())
            .label(index, "index")
            .hint("lists, strings, dicts and ranges can be indexed"),
        IndexErr::BadIndexType if matches!(i, Value::Big(_)) => Diag::new(
            format!(
                "index {} out of bounds for {} of length {}",
                i.preview(),
                b.type_name(),
                b.count().unwrap_or(0)
            ),
            index,
        )
        .primary_text("index beyond 64 bits")
        .label(base, b.type_name()),
        IndexErr::BadIndexType => Diag::new(
            format!("cannot index {} with {}", b.type_name(), i.type_name()),
            index,
        )
        .primary_text(i.describe())
        .label(base, b.type_name())
        .hint("lists, strings and ranges take an integer or a range as index"),
        IndexErr::Immutable => Diag::new("strings are immutable", base)
            .hint("build a new string instead, e.g. with `|`, or `.chars` to get a list"),
        IndexErr::Other(msg) => Diag::new(msg, index),
    };
    d.into()
}
