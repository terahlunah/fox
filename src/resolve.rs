//! Name resolution: annotates the parsed tree with frame slots, so the evaluator indexes a
//! vector instead of searching for names.
//!
//! Each function (a lambda, or the script itself) has one frame of slots. A scope (a lambda's
//! root, a `for` pattern, a `{...}` block) owns a contiguous range of slots, one per name it
//! declares directly: a name that is assigned in it, or a parameter, captured name or loop
//! pattern. The script's own top level is not a scope: its names are globals.
//!
//! A name occurrence gets a `Var`: the slots of every scope in its function that declares the
//! name, innermost first. Slots are `Option`s at run time and assignment is dynamic (a name
//! assigned only on some paths is unassigned elsewhere), so the evaluator takes the first slot
//! that holds a value and otherwise falls back to the global and builtin tables.

use std::{ops::Range, rc::Rc};

use crate::{ast::*, diag::Diag};

/// Resolves the whole script in place and returns the slots of its own frame.
pub fn resolve(stmts: &mut [Expr]) -> Result<FrameInfo, Vec<Diag>> {
    let mut r = Resolver {
        funcs: vec![Func::default()],
        errors: Vec::new(),
        builtins: crate::builtins::all().count() as u32,
    };
    for s in stmts {
        r.expr(s);
    }
    if r.errors.is_empty() {
        Ok(r.funcs.pop().unwrap().info())
    } else {
        Err(r.errors)
    }
}

/// The names a scope declares, with the slot of each.
#[derive(Default)]
struct Scope {
    slots: Vec<(u32, u32)>,
}

/// A function being resolved: its open scopes and the name of every slot allocated so far.
#[derive(Default)]
struct Func {
    scopes: Vec<Scope>,
    slot_names: Vec<u32>,
    /// Names copied in from the creating function (always empty for the script).
    captured: Vec<u32>,
}

impl Func {
    /// Opens a scope declaring `ids` (duplicates share a slot); returns its slot range.
    fn enter(&mut self, ids: &[u32]) -> Range<u32> {
        let start = self.slot_names.len() as u32;
        let mut scope = Scope::default();
        for &id in ids {
            if scope.slots.iter().all(|&(k, _)| k != id) {
                scope.slots.push((id, self.slot_names.len() as u32));
                self.slot_names.push(id);
            }
        }
        self.scopes.push(scope);
        start..self.slot_names.len() as u32
    }

    fn leave(&mut self) {
        self.scopes.pop();
    }

    fn var(&self, id: u32) -> Var {
        Var(self
            .scopes
            .iter()
            .rev()
            .filter_map(|s| {
                s.slots
                    .iter()
                    .find(|&&(k, _)| k == id)
                    .map(|&(_, slot)| slot)
            })
            .collect())
    }

    fn info(self) -> FrameInfo {
        FrameInfo {
            slot_names: self.slot_names.into(),
        }
    }
}

struct Resolver {
    funcs: Vec<Func>,
    errors: Vec<Diag>,
    /// Ids below this are builtin names (see `ast::Interner`).
    builtins: u32,
}

impl Resolver {
    fn func(&mut self) -> &mut Func {
        self.funcs.last_mut().unwrap()
    }

    /// A lambda holds a copy of a name captured from its creator, so writing it would be lost
    /// (a global is never captured and is written directly).
    fn check_assign(&mut self, n: &Name, span: crate::diag::Span) {
        self.check_binding(n, span);
        if self.funcs.last().unwrap().captured.contains(&n.id) {
            self.errors.push(
                Diag::new(format!("cannot assign captured variable `{n}`"), span)
                    .primary_text("a copy from the enclosing function")
                    .hint("a lambda gets copies of its creator's local variables; return the new value, or use a top-level variable"),
            );
        }
    }

    fn check_assign_pattern(&mut self, p: &Pattern) {
        match p {
            Pattern::Name(n, _, span) => self.check_assign(n, *span),
            Pattern::Wild(_) => {}
            Pattern::List(ps, _) => ps.iter().for_each(|p| self.check_assign_pattern(p)),
        }
    }

    /// Builtin names cannot be bound, so a name that is not a variable always reads the builtin.
    fn check_binding(&mut self, n: &Name, span: crate::diag::Span) {
        if n.id < self.builtins {
            self.errors.push(
                Diag::new(format!("`{n}` is a builtin"), span)
                    .primary_text("cannot be assigned or declared")
                    .hint("pick another name"),
            );
        }
    }

    fn check_declared_pattern(&mut self, p: &Pattern) {
        match p {
            Pattern::Name(n, _, span) => self.check_binding(n, *span),
            Pattern::Wild(_) => {}
            Pattern::List(ps, _) => ps.iter().for_each(|p| self.check_declared_pattern(p)),
        }
    }

    fn block(&mut self, b: &mut Block) {
        let mut ids = Vec::new();
        for s in &b.stmts {
            collect(s, &mut ids);
        }
        b.scope = self.func().enter(&ids);
        for s in &mut b.stmts {
            self.expr(s);
        }
        self.func().leave();
    }

    fn pattern(&mut self, p: &mut Pattern) {
        match p {
            Pattern::Name(n, var, _) => *var = self.func().var(n.id),
            Pattern::Wild(_) => {}
            Pattern::List(ps, _) => ps.iter_mut().for_each(|p| self.pattern(p)),
        }
    }

    fn lambda(&mut self, def: &mut LambdaDef) {
        let mut ids = Vec::new();
        for p in &def.params {
            pattern_names(p, &mut ids);
        }
        // A used name the creator may hold is captured, unless a parameter takes the slot.
        let params = ids.len();
        let creator = self.funcs.last().unwrap();
        let mut sources = Vec::new();
        for n in &def.uses {
            let src = creator.var(n.id);
            if !src.0.is_empty() && !ids[..params].contains(&n.id) {
                ids.push(n.id);
                sources.push((n.id, src));
            }
        }
        for s in &def.body.stmts {
            collect(s, &mut ids);
        }
        self.funcs.push(Func {
            captured: sources.iter().map(|&(id, _)| id).collect(),
            ..Func::default()
        });
        self.func().enter(&ids);
        def.captures = sources
            .into_iter()
            .map(|(id, src)| (self.func().var(id).0[0], src))
            .collect();
        for p in &mut def.params {
            self.check_declared_pattern(p);
            self.pattern(p);
        }
        for s in &mut def.body.stmts {
            self.expr(s);
        }
        def.frame = self.funcs.pop().unwrap().info();
    }

    fn expr(&mut self, e: &mut Expr) {
        match &mut e.kind {
            ExprKind::Nil
            | ExprKind::Bool(_)
            | ExprKind::Int(_)
            | ExprKind::Big(_)
            | ExprKind::Float(_)
            | ExprKind::Input
            | ExprKind::Break
            | ExprKind::Continue => {}
            ExprKind::Str(pieces) => {
                for p in pieces {
                    if let StrPiece::Expr(x) = p {
                        self.expr(x);
                    }
                }
            }
            ExprKind::Name(n, var) => *var = self.func().var(n.id),
            ExprKind::List(xs) | ExprKind::Set(xs) => xs.iter_mut().for_each(|x| self.expr(x)),
            ExprKind::Dict { entries, default } => {
                for (k, v) in entries {
                    self.expr(k);
                    self.expr(v);
                }
                if let Some(d) = default {
                    self.expr(d);
                }
            }
            ExprKind::Unary(_, x) | ExprKind::Print(x) | ExprKind::Dbg(x) | ExprKind::Check(x) => {
                self.expr(x)
            }
            ExprKind::Ret(x) => {
                if let Some(x) = x {
                    self.expr(x);
                }
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                self.expr(lhs);
                self.expr(rhs);
            }
            ExprKind::Ternary(a, b, c) => {
                self.expr(a);
                self.expr(b);
                self.expr(c);
            }
            ExprKind::Range { start, end, .. } => {
                self.expr(start);
                if let Some(x) = end {
                    self.expr(x);
                }
            }
            ExprKind::Call { callee, args } => {
                self.expr(callee);
                args.iter_mut().for_each(|a| self.expr(a));
            }
            ExprKind::Index { base, index } => {
                self.expr(base);
                self.expr(index);
            }
            ExprKind::Lambda(def) => {
                // The parser shares a lambda only after resolution.
                self.lambda(Rc::get_mut(def).expect("lambda is not shared before resolution"));
            }
            ExprKind::If { cond, then, els } => {
                self.expr(cond);
                self.block(then);
                if let Some(x) = els {
                    self.expr(x);
                }
            }
            ExprKind::Block(b) => self.block(b),
            ExprKind::While { cond, body } => {
                self.expr(cond);
                self.block(body);
            }
            ExprKind::For {
                pat,
                iter,
                body,
                scope,
            } => {
                self.expr(iter);
                let mut ids = Vec::new();
                pattern_names(pat, &mut ids);
                *scope = self.func().enter(&ids);
                self.check_declared_pattern(pat);
                self.pattern(pat);
                self.block(body);
                self.func().leave();
            }
            ExprKind::Assign { target, value, .. } => {
                match target {
                    Target::Pattern(p) => {
                        self.check_assign_pattern(p);
                        self.pattern(p)
                    }
                    Target::Index {
                        name,
                        var,
                        indices,
                        name_span,
                    } => {
                        self.check_assign(name, *name_span);
                        *var = self.func().var(name.id);
                        indices.iter_mut().for_each(|i| self.expr(i));
                    }
                }
                self.expr(value);
            }
        }
    }
}

fn pattern_names(p: &Pattern, out: &mut Vec<u32>) {
    match p {
        Pattern::Name(n, ..) => out.push(n.id),
        Pattern::Wild(_) => {}
        Pattern::List(ps, _) => ps.iter().for_each(|p| pattern_names(p, out)),
    }
}

/// The names assigned by `e` in the scope it is evaluated in: nested blocks, loop bodies and
/// lambdas are scopes of their own, but an `else if` condition and a loop's iterable are not.
fn collect(e: &Expr, out: &mut Vec<u32>) {
    match &e.kind {
        ExprKind::Assign { target, value, .. } => {
            match target {
                Target::Pattern(p) => pattern_names(p, out),
                Target::Index { name, indices, .. } => {
                    out.push(name.id);
                    indices.iter().for_each(|i| collect(i, out));
                }
            }
            collect(value, out);
        }
        ExprKind::Str(pieces) => {
            for p in pieces {
                if let StrPiece::Expr(x) = p {
                    collect(x, out);
                }
            }
        }
        ExprKind::List(xs) | ExprKind::Set(xs) => xs.iter().for_each(|x| collect(x, out)),
        ExprKind::Dict { entries, default } => {
            for (k, v) in entries {
                collect(k, out);
                collect(v, out);
            }
            if let Some(d) = default {
                collect(d, out);
            }
        }
        ExprKind::Unary(_, x) | ExprKind::Print(x) | ExprKind::Dbg(x) | ExprKind::Check(x) => {
            collect(x, out)
        }
        ExprKind::Ret(x) => {
            if let Some(x) = x {
                collect(x, out);
            }
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            collect(lhs, out);
            collect(rhs, out);
        }
        ExprKind::Ternary(a, b, c) => {
            collect(a, out);
            collect(b, out);
            collect(c, out);
        }
        ExprKind::Range { start, end, .. } => {
            collect(start, out);
            if let Some(x) = end {
                collect(x, out);
            }
        }
        ExprKind::Call { callee, args } => {
            collect(callee, out);
            args.iter().for_each(|a| collect(a, out));
        }
        ExprKind::Index { base, index } => {
            collect(base, out);
            collect(index, out);
        }
        ExprKind::If { cond, els, .. } => {
            collect(cond, out);
            if let Some(x) = els {
                collect(x, out);
            }
        }
        ExprKind::While { cond, .. } => collect(cond, out),
        ExprKind::For { iter, .. } => collect(iter, out),
        ExprKind::Nil
        | ExprKind::Bool(_)
        | ExprKind::Int(_)
        | ExprKind::Big(_)
        | ExprKind::Float(_)
        | ExprKind::Name(..)
        | ExprKind::Input
        | ExprKind::Lambda(_)
        | ExprKind::Block(_)
        | ExprKind::Break
        | ExprKind::Continue => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lexer, parser};

    fn program(src: &str) -> Program {
        let (toks, errs) = lexer::lex(src);
        assert!(errs.is_empty());
        parser::parse(src, toks).unwrap_or_else(|e| panic!("{}", e[0].render("t", src, false)))
    }

    /// The lambda assigned by the first statement, `f = {...}`.
    fn lambda(p: &Program) -> Rc<LambdaDef> {
        match &p.stmts[0].kind {
            ExprKind::Assign { value, .. } => match &value.kind {
                ExprKind::Lambda(d) => d.clone(),
                k => panic!("not a lambda: {k:?}"),
            },
            k => panic!("not an assignment: {k:?}"),
        }
    }

    fn slots(v: &Var) -> Vec<u32> {
        v.0.to_vec()
    }

    #[test]
    fn top_level_names_are_globals() {
        let p = program("x = 1\ny = x");
        assert!(p.frame.slot_names.is_empty());
        let ExprKind::Assign { target, value, .. } = &p.stmts[1].kind else {
            panic!()
        };
        let Target::Pattern(Pattern::Name(_, var, _)) = target else {
            panic!()
        };
        assert!(var.0.is_empty());
        let ExprKind::Name(_, var) = &value.kind else {
            panic!()
        };
        assert!(var.0.is_empty());
    }

    #[test]
    fn top_level_block_names_get_main_slots() {
        let p = program("if true { a = 1; a }");
        assert_eq!(p.frame.slot_names.len(), 1);
        let ExprKind::If { then, .. } = &p.stmts[0].kind else {
            panic!()
        };
        assert_eq!(then.scope, 0..1);
        let ExprKind::Name(_, var) = &then.stmts[1].kind else {
            panic!()
        };
        assert_eq!(slots(var), [0]);
    }

    #[test]
    fn inner_scopes_list_slots_innermost_first() {
        let p = program("f = {n: if true { n = 2; n }; n}");
        let def = lambda(&p);
        // Root: `n`; the `if` block declares its own `n`.
        assert_eq!(def.frame.slot_names.len(), 2);
        let ExprKind::If { then, .. } = &def.body.stmts[0].kind else {
            panic!()
        };
        assert_eq!(then.scope, 1..2);
        let ExprKind::Name(_, inner) = &then.stmts[1].kind else {
            panic!()
        };
        assert_eq!(slots(inner), [1, 0]);
        let ExprKind::Name(_, outer) = &def.body.stmts[1].kind else {
            panic!()
        };
        assert_eq!(slots(outer), [0]);
    }

    #[test]
    fn for_pattern_has_its_own_scope() {
        let p = program("f = {for [a, b] in [[1, 2]] { a }}");
        let def = lambda(&p);
        let ExprKind::For {
            pat, body, scope, ..
        } = &def.body.stmts[0].kind
        else {
            panic!()
        };
        assert_eq!(*scope, 0..2);
        assert_eq!(body.scope, 2..2);
        let Pattern::List(ps, _) = pat else { panic!() };
        let Pattern::Name(_, b, _) = &ps[1] else {
            panic!()
        };
        assert_eq!(slots(b), [1]);
    }

    #[test]
    fn captures_pair_callee_slots_with_creator_slots() {
        let p = program("f = {a: b = 1; g = 2; {a + b + z}}");
        let def = lambda(&p);
        let ExprKind::Lambda(inner) = &def.body.stmts[2].kind else {
            panic!()
        };
        // `z` is not held by `f`'s frame, so it is not captured.
        let caps: Vec<_> = inner.captures.iter().map(|(d, s)| (*d, slots(s))).collect();
        assert_eq!(caps, [(0, vec![0]), (1, vec![1])]);
        assert_eq!(inner.frame.slot_names.len(), 2);
    }

    #[test]
    fn a_parameter_is_not_captured() {
        let p = program("f = {k: {k: k}}");
        let def = lambda(&p);
        let ExprKind::Lambda(inner) = &def.body.stmts[0].kind else {
            panic!()
        };
        assert!(inner.captures.is_empty());
        assert_eq!(inner.frame.slot_names.len(), 1);
    }

    #[test]
    fn captures_chain_through_nested_lambdas() {
        let p = program("f = {a: {b: {a + b}}}");
        let def = lambda(&p);
        let ExprKind::Lambda(mid) = &def.body.stmts[0].kind else {
            panic!()
        };
        let ExprKind::Lambda(inner) = &mid.body.stmts[0].kind else {
            panic!()
        };
        // The middle lambda holds `a` only so that the inner one can capture it.
        assert_eq!(mid.captures.len(), 1);
        assert_eq!(slots(&inner.captures[0].1), [1]);
        assert_eq!(slots(&inner.captures[1].1), [0]);
    }
}
