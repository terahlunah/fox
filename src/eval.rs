//! Tree-walking evaluator.
//!
//! Scoping: a function call gets a `Frame` of slots, one per name a scope of that function
//! declares (`resolve.rs`). The script's outermost block lives in `Interp::globals` instead,
//! which is how functions see (and write) top-level names at call time.
//! Anonymous lambdas share their enclosing function's variables through `Frame::cells`.

use std::{
    cell::{RefCell, RefMut},
    io::Write,
    ops::{Deref, DerefMut, Range},
    rc::Rc,
};

use crate::{
    ast::*,
    builtins::{self, Builtin, Ctx},
    compile,
    diag::{self, Diag, Span, TraceFrame, closest},
    ops::{self, IndexErr, OpErr},
    value::{Closure, Func, MemoKey, RangeVal, Value},
};

/// Deepest nesting of Fox calls before a "recursion too deep" error.
const MAX_DEPTH: usize = 100_000;

pub enum Flow {
    Break,
    Continue,
    /// `ret`: unwinds to the lambda call that runs the body. Boxed so `R` stays the size of a
    /// `Value`: a bare `Value` here would widen every closure's result.
    Ret(Box<Value>),
    Err(Box<Diag>),
}

impl From<Diag> for Flow {
    fn from(d: Diag) -> Flow {
        Flow::Err(Box::new(d))
    }
}

pub type R<T = Value> = Result<T, Flow>;

/// A variable shared between a function and the anonymous lambdas it creates; `None` while
/// unassigned.
pub type Cell = Rc<RefCell<Option<Value>>>;

/// A captured variable as a closure holds it: a copy, or the shared cell.
#[derive(Clone)]
pub enum Captured {
    Copy(Value),
    Shared(Cell),
}

/// A variable borrowed for an in-place update.
pub(crate) enum VarMut<'a> {
    Plain(&'a mut Value),
    Cell(RefMut<'a, Value>),
}

impl Deref for VarMut<'_> {
    type Target = Value;
    fn deref(&self) -> &Value {
        match self {
            VarMut::Plain(v) => v,
            VarMut::Cell(v) => v,
        }
    }
}

impl DerefMut for VarMut<'_> {
    fn deref_mut(&mut self) -> &mut Value {
        match self {
            VarMut::Plain(v) => v,
            VarMut::Cell(v) => v,
        }
    }
}

pub struct Frame {
    /// The slots of `FrameInfo`; `None` is unassigned (or held in `cells`).
    pub(crate) slots: Vec<Option<Value>>,
    /// Per slot, the cell of a variable shared with anonymous lambdas, which then holds the
    /// value instead of the slot. Empty when the function shares nothing, so that its frames
    /// skip every cell check.
    cells: Vec<Option<Cell>>,
    /// The name id held by each slot, for error messages.
    names: Rc<[u32]>,
}

impl Frame {
    /// A frame over the pooled vectors `slots` and `cells`, resized to the function's slots.
    fn new(info: &FrameInfo, mut slots: Vec<Option<Value>>, mut cells: Vec<Option<Cell>>) -> Frame {
        slots.resize(info.slot_names.len(), None);
        if !info.shared.is_empty() {
            cells.resize(info.slot_names.len(), None);
        }
        Frame {
            slots,
            cells,
            names: info.slot_names.clone(),
        }
    }

    /// Unassigns the slots of a scope that is being left.
    pub(crate) fn clear(&mut self, scope: &Range<u32>) {
        let r = scope.start as usize..scope.end as usize;
        self.slots[r.clone()].fill(None);
        if !self.cells.is_empty() {
            self.cells[r].fill(None);
        }
    }

    #[inline]
    fn cell(&self, i: usize) -> Option<&Cell> {
        self.cells.get(i)?.as_ref()
    }

    // The methods below take `CELLS`: whether the slots may be in cells. A variable that no
    // anonymous lambda shares (known when compiling) passes false and skips every cell check.

    #[inline]
    fn is_set<const CELLS: bool>(&self, i: usize) -> bool {
        self.slots[i].is_some() || CELLS && self.cell(i).is_some_and(|c| c.borrow().is_some())
    }

    /// The first slot of `var` that holds a value.
    #[inline]
    pub(crate) fn find<const CELLS: bool>(&self, var: &Var) -> Option<usize> {
        var.0
            .iter()
            .map(|&s| s as usize)
            .find(|&s| self.is_set::<CELLS>(s))
    }

    #[inline]
    fn get<const CELLS: bool>(&self, i: usize) -> Option<Value> {
        match &self.slots[i] {
            Some(v) => Some(v.clone()),
            None if CELLS => self.cell(i)?.borrow().clone(),
            None => None,
        }
    }

    /// Rebinds slot `i`; a cell is written through, so every lambda sharing it sees the value.
    #[inline]
    fn set<const CELLS: bool>(&mut self, i: usize, v: Value) {
        if CELLS && let Some(c) = self.cell(i) {
            *c.borrow_mut() = Some(v);
        } else {
            self.slots[i] = Some(v);
        }
    }

    /// Binds a new variable in slot `i` (a parameter, a loop pattern), not shared with anyone.
    fn declare(&mut self, i: usize, v: Value) {
        self.slots[i] = Some(v);
        if !self.cells.is_empty() {
            self.cells[i] = None;
        }
    }

    /// Matches `v` against a `match` arm's pattern, declaring its names in their arm slots.
    pub(crate) fn matches(&mut self, p: &Pattern, v: &Value) -> bool {
        match p {
            Pattern::Name(_, var, _) => {
                self.declare(var.0[0] as usize, v.clone());
                true
            }
            Pattern::Wild(_) => true,
            Pattern::Lit(x, _) => x == v,
            // The first occurrence was just declared, so its value is in the slot.
            Pattern::Same(_, var, _) => self.slots[var.0[0] as usize].as_ref() == Some(v),
            Pattern::List(ps, _) => v.as_list().is_some_and(|l| {
                l.len() == ps.len() && ps.iter().zip(l.iter()).all(|(p, x)| self.matches(p, x))
            }),
        }
    }

    fn var_mut<const CELLS: bool>(&mut self, i: usize) -> Option<VarMut<'_>> {
        match &mut self.slots[i] {
            Some(v) => Some(VarMut::Plain(v)),
            None if !CELLS => None,
            None => RefMut::filter_map(self.cells.get(i)?.as_ref()?.borrow_mut(), Option::as_mut)
                .ok()
                .map(VarMut::Cell),
        }
    }

    /// The cell of slot `i` for an anonymous lambda: the variable moves into a new cell
    /// (unassigned if it has no value yet) unless it already has one.
    fn share(&mut self, i: usize) -> Cell {
        let v = self.slots[i].take();
        self.cells[i]
            .get_or_insert_with(|| Rc::new(RefCell::new(v)))
            .clone()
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

/// Lexes, parses and runs `src` (shown as `file` in diagnostics): stdout goes to `out`, `dbg`
/// output and every diagnostic to `err`. The exit code is 1 on an error or when a `?` check
/// failed. The one driver shared by the CLI and the playground.
pub fn run_source(
    file: &str,
    src: &str,
    input: String,
    out: Box<dyn Write>,
    mut err: Box<dyn Write>,
    color: bool,
) -> (u8, Checks) {
    let none = Checks::default();
    let report = |errs: &[Diag], err: &mut Box<dyn Write>| {
        for e in errs {
            let _ = err.write_all(e.render(file, src, color).as_bytes());
        }
        1
    };
    let (toks, lex_errs) = crate::lexer::lex(src);
    if !lex_errs.is_empty() {
        return (report(&lex_errs, &mut err), none);
    }
    let prog = match crate::parser::parse(src, toks) {
        Ok(p) => p,
        Err(errs) => return (report(&errs, &mut err), none),
    };
    for w in &prog.warnings {
        let _ = err.write_all(w.render(file, src, color).as_bytes());
    }
    let mut interp = Interp::new(input, out, err);
    interp.set_source(src);
    interp.set_report(file, color);
    let result = interp.run(&prog);
    interp.flush();
    let checks = interp.checks();
    let code = match result {
        Ok(()) => u8::from(checks.failed > 0),
        Err(d) => report(&[*d], &mut interp.err),
    };
    (code, checks)
}

pub struct Interp {
    /// Top-level variables by `Name::id`; `None` is unassigned.
    globals: Vec<Option<Value>>,
    /// The builtins in registry order: the values of the ids below `builtins.len()`.
    builtins: Vec<Value>,
    /// Name text by id, for error messages.
    names: Rc<[Name]>,
    pub(crate) input: Value,
    out: Box<dyn Write>,
    /// Debug output and failed-check reports.
    err: Box<dyn Write>,
    src: String,
    /// Script path and color choice for diagnostics that do not stop the run (failed checks).
    report: (String, bool),
    pub(crate) checks: Checks,
    depth: usize,
    /// Emptied slot vectors of finished calls, reused so a call does not allocate its frame.
    frame_pool: Vec<Vec<Option<Value>>>,
    /// The same for the cell vectors of functions that share variables.
    cell_pool: Vec<Vec<Option<Cell>>>,
}

/// How many `?` checks ran and how many of them failed.
#[derive(Clone, Copy, Default)]
pub struct Checks {
    pub run: u32,
    pub failed: u32,
}

impl Interp {
    pub fn new(input: String, out: Box<dyn Write>, err: Box<dyn Write>) -> Interp {
        let builtins = builtins::all().map(Value::builtin).collect();
        Interp {
            globals: Vec::new(),
            builtins,
            names: Rc::from([]),
            input: Value::str(input),
            out,
            err,
            src: String::new(),
            report: (String::new(), false),
            checks: Checks::default(),
            depth: 0,
            frame_pool: Vec::new(),
            cell_pool: Vec::new(),
        }
    }

    /// Runs the script; output happens only through `print`.
    pub fn run(&mut self, prog: &Program) -> Result<(), Box<Diag>> {
        self.names = prog.names.clone();
        self.globals.resize(self.names.len(), None);
        let mut f = Frame::new(&prog.frame, Vec::new(), Vec::new());
        for s in &compile::program(prog) {
            match s(self, &mut f) {
                Ok(_) => {}
                Err(Flow::Err(d)) => return Err(d),
                Err(_) => unreachable!(
                    "break/continue/ret outside their context is rejected by the parser"
                ),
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

    /// `@@` and `dbg`: writes `v` to stderr with the line of the statement at `span`.
    pub(crate) fn dbg_value(&mut self, v: &Value, span: Span) {
        let line = format!("[line {}] {}\n", self.line_of(span.start), v.repr());
        let _ = self.err.write_all(line.as_bytes());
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

    pub(crate) fn lookup<const CELLS: bool>(
        &self,
        n: &Name,
        var: &Var,
        span: Span,
        f: &Frame,
    ) -> R {
        if let Some(i) = f.find::<CELLS>(var) {
            return Ok(f.get::<CELLS>(i).unwrap());
        }
        self.lookup_outer(n, span, f)
    }

    /// A name that is not in the frame: the global, else the builtin, else an error.
    pub(crate) fn lookup_outer(&self, n: &Name, span: Span, f: &Frame) -> R {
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
            .names
            .iter()
            .enumerate()
            .filter(|&(i, _)| f.is_set::<true>(i))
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

    /// Binds `n` following the scoping rules: rebind a visible name, else write the global (a
    /// function too), else create a local.
    pub(crate) fn assign_name<const CELLS: bool>(
        &mut self,
        f: &mut Frame,
        n: &Name,
        var: &Var,
        v: Value,
    ) {
        if let Some(i) = f.find::<CELLS>(var) {
            f.set::<CELLS>(i, v);
        } else if var.0.is_empty() || self.globals[n.id as usize].is_some() {
            self.globals[n.id as usize] = Some(v);
        } else {
            f.set::<CELLS>(var.0[0] as usize, v);
        }
    }

    /// Moves a variable's value out (leaving nil) so in-place updates see a unique `Rc`.
    fn take_var<const CELLS: bool>(&mut self, f: &mut Frame, n: &Name, var: &Var) -> Option<Value> {
        let mut v = self.var_slot::<CELLS>(f, n, var)?;
        Some(std::mem::replace(&mut *v, Value::Nil))
    }

    /// Mutable slot of a variable: the first assigned frame slot, else the global.
    fn var_slot<'a, const CELLS: bool>(
        &'a mut self,
        f: &'a mut Frame,
        n: &Name,
        var: &Var,
    ) -> Option<VarMut<'a>> {
        match f.find::<CELLS>(var) {
            Some(i) => f.var_mut::<CELLS>(i),
            None => self.globals[n.id as usize].as_mut().map(VarMut::Plain),
        }
    }

    /// Matches `v` against a pattern; `assign` rebinds visible names, otherwise names are declared.
    pub(crate) fn bind<const CELLS: bool>(
        &mut self,
        p: &Pattern,
        v: Value,
        f: &mut Frame,
        assign: bool,
    ) -> R<()> {
        match p {
            Pattern::Name(n, var, _) => {
                if assign {
                    self.assign_name::<CELLS>(f, n, var, v);
                } else {
                    f.declare(var.0[0] as usize, v);
                }
                Ok(())
            }
            Pattern::Wild(_) => Ok(()),
            Pattern::Lit(..) | Pattern::Same(..) => {
                unreachable!("refutable patterns only appear in match arms")
            }
            Pattern::List(ps, span) => match v.as_list() {
                Some(l) if l.len() == ps.len() => {
                    for (p, x) in ps.iter().zip(l.iter()) {
                        self.bind::<CELLS>(p, x.clone(), f, assign)?;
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
        let _ = self.err.write_all(rendered.as_bytes());
        Ok(())
    }

    /// `name op= rhs`; `spans` are the statement, the target and the right side. Gives the stored
    /// value when `want`, else nil.
    pub(crate) fn assign_compound<const CELLS: bool>(
        &mut self,
        f: &mut Frame,
        (n, var): (&Name, &Var),
        op: BinOp,
        rhs: Value,
        spans: [Span; 3],
        want: bool,
    ) -> R {
        let [site, target, value] = spans;
        let Some(cur) = self.take_var::<CELLS>(f, n, var) else {
            return Err(self.unknown_name(n, site, f).into());
        };
        let new = ops::binary_owned(op, cur, &rhs)
            .map_err(|(l, er)| op_diag(op, er, &l, &rhs, target, value, site))?;
        let shown = if want { new.clone() } else { Value::Nil };
        self.assign_name::<CELLS>(f, n, var, new);
        Ok(shown)
    }

    /// `name |= [e, ...]` or `name |= &[e, ...]` with the literal's elements already evaluated:
    /// they go straight into the list or set, with no temporary collection. Any other left side
    /// falls back to `assign_compound`.
    pub(crate) fn extend_name<const CELLS: bool>(
        &mut self,
        f: &mut Frame,
        (n, var): (&Name, &Var),
        items: Vec<Value>,
        set: bool,
        spans: [Span; 3],
        want: bool,
    ) -> R {
        let Some(cur) = self.take_var::<CELLS>(f, n, var) else {
            return Err(self.unknown_name(n, spans[0], f).into());
        };
        let new = match (cur, set) {
            (Value::Set(mut s), true) => {
                Rc::make_mut(&mut s).extend(items);
                Value::Set(s)
            }
            (mut l, false) if l.is_list() => {
                l.make_list_mut().expect("a list").extend(items);
                l
            }
            (cur, _) => {
                self.assign_name::<CELLS>(f, n, var, cur);
                let rhs = if set {
                    Value::Set(Rc::new(items.into_iter().collect()))
                } else {
                    Value::list(items)
                };
                return self.assign_compound::<CELLS>(f, (n, var), BinOp::BitOr, rhs, spans, want);
            }
        };
        let shown = if want { new.clone() } else { Value::Nil };
        self.assign_name::<CELLS>(f, n, var, new);
        Ok(shown)
    }

    /// `name[i][j]... = rhs` or `op=`. Gives the stored value when `want`, else nil.
    pub(crate) fn assign_index<const CELLS: bool>(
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
                let mut cur = self.lookup::<CELLS>(name, var, name_span, f)?;
                for (n, i) in idxs.iter().enumerate() {
                    let next = ops::index(&cur, i)
                        .map_err(|er| index_diag(er, &cur, i, name_span, idx_spans[n]))?;
                    cur = next;
                }
                // Drop the container's reference to the element so `cur` is
                // unique and `d[k] |= [x]` extends it in place instead of copying.
                if let Some(mut slot) = self.var_slot::<CELLS>(f, name, var) {
                    let _ = ops::assign_index(&mut slot, &idxs, Value::Nil);
                }
                ops::binary_owned(op, cur, &rhs)
                    .map_err(|(l, er)| op_diag(op, er, &l, &rhs, name_span, value_span, site))?
            }
        };
        let Some(mut slot) = self.var_slot::<CELLS>(f, name, var) else {
            return Err(self.unknown_name(name, name_span, f).into());
        };
        let shown = if want { new.clone() } else { Value::Nil };
        if let Err((at, er)) = ops::assign_index(&mut slot, &idxs, new) {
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
        let cells = match def.frame.shared.is_empty() {
            true => Vec::new(),
            false => self.cell_pool.pop().unwrap_or_default(),
        };
        let mut fr = Frame::new(&def.frame, self.frame_pool.pop().unwrap_or_default(), cells);
        for (dest, v) in &c.captured {
            match v {
                Captured::Copy(v) => fr.slots[*dest as usize] = Some(v.clone()),
                Captured::Shared(c) => fr.cells[*dest as usize] = Some(c.clone()),
            }
        }
        self.depth += 1;
        let r = self.run_body(def, args, &mut fr, info.via);
        self.depth -= 1;
        fr.slots.clear();
        self.frame_pool.push(fr.slots);
        if !fr.cells.is_empty() {
            fr.cells.clear();
            self.cell_pool.push(fr.cells);
        }
        r.or_else(|fl| match fl {
            Flow::Ret(v) => Ok(*v),
            Flow::Err(mut d) => {
                d.trace.push(TraceFrame {
                    name: name.unwrap_or("{lambda}").to_string(),
                    site: info.site,
                    via: info.via,
                });
                Err(Flow::Err(d))
            }
            other => Err(other),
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
            self.bind::<false>(p, args.next().unwrap_or(Value::Nil), fr, false)
                .map_err(|fl| match fl {
                    Flow::Err(d) => Flow::Err(Box::new(with_callback_shape(*d, via))),
                    other => other,
                })?;
        }
        def.code.get(def)(self, fr)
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

/// `l op r` for a non-short-circuit operator; integer fast paths live in `compile.rs`.
pub(crate) fn binary_values(
    op: BinOp,
    l: &Value,
    r: &Value,
    lspan: Span,
    rspan: Span,
    op_span: Span,
) -> R {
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

/// A function value for a lambda expression: copies of the creator's captured variables, or the
/// variables themselves (as cells) for a shared capture.
pub(crate) fn make_closure(def: &Rc<LambdaDef>, f: &mut Frame) -> Value {
    let captured = def
        .captures
        .iter()
        .filter_map(|c| {
            let found = f.find::<true>(&c.src);
            let v = if c.shared {
                // An unassigned variable is shared too, in the slot an assignment would bind.
                Captured::Shared(f.share(found.unwrap_or(c.src.0[0] as usize)))
            } else {
                Captured::Copy(f.get::<true>(found?)?)
            };
            Some((c.dest, v))
        })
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

/// The truth value of a condition; functions have none, which is nearly always a missing call or
/// a `.` lambda nested in another one.
pub(crate) fn truth(v: &Value, span: Span) -> Result<bool, Flow> {
    v.truth().ok_or_else(|| {
        Diag::new("a function is not a truth value", span)
            .primary_text(v.describe())
            .hint("call the function (`f(x)`), or check for a `.` lambda nested by mistake")
            .into()
    })
}

/// No arm of a `match` matched `v`, the value of the expression at `span`.
pub(crate) fn no_arm(v: &Value, span: Span) -> Flow {
    Diag::new("no match arm matches the value", span)
        .primary_text(format!("is {}", v.preview()))
        .hint("add a final `_:` arm for the other values")
        .into()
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

pub(crate) fn op_diag(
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
