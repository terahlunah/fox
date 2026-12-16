//! Pratt parser with statement-level error recovery.
//!
//! Newlines arrive as tokens. Inside `()`/`[]` the parser skips them transparently (`nl_depth`),
//! and a `{}` block resets that, so lambdas inside list literals see newlines again.

use std::rc::Rc;

use crate::{
    ast::*,
    diag::{Diag, Span, line_col},
    lexer::{StrPart, Tok, Token},
    resolve,
    value::Value,
};

type PResult<T> = Result<T, Diag>;

// Binding levels, higher binds tighter. Ternary is level 1, `not` 4 (operand: comparisons),
// negation 14 (operand: `**`). Shifts sit between `..` and `+`, so `0..1 << 3` is `0..(1 << 3)`.
const LVL_OR: u8 = 2;
const LVL_AND: u8 = 3;
const LVL_CMP: u8 = 5;
const LVL_COALESCE: u8 = 6;
const LVL_RANGE: u8 = 10;
const LVL_SHIFT: u8 = 11;
const LVL_ADD: u8 = 12;
const LVL_MUL: u8 = 13;
const LVL_POW: u8 = 15;

pub fn parse(src: &str, toks: Vec<Token>) -> Result<Program, Vec<Diag>> {
    let mut p = Parser {
        src,
        toks,
        pos: 0,
        nl_depth: 0,
        loop_depth: 0,
        frames: Vec::new(),
        arm_blocks: Vec::new(),
        names: Interner::default(),
        errors: Vec::new(),
    };
    let mut stmts = p.stmts(true);
    let mut warnings = Vec::new();
    for s in &stmts {
        p.dropped(s, true, &mut warnings);
    }
    let errors = match p.errors.is_empty() {
        true => match resolve::resolve(&mut stmts) {
            Ok(frame) => {
                return Ok(Program {
                    stmts,
                    names: p.names.into_names(),
                    frame,
                    warnings,
                });
            }
            Err(errs) => errs,
        },
        false => p.errors,
    };
    let mut all: Vec<Diag> = errors.into_iter().chain(warnings).collect();
    all.sort_by_key(|d| d.primary_span().start);
    Err(all)
}

/// A lambda being parsed: tracks implicit parameter use and the names its body mentions.
struct LFrame {
    explicit: bool,
    max_param: u32,
    uses: Vec<Name>,
}

struct Parser<'a> {
    src: &'a str,
    toks: Vec<Token>,
    pos: usize,
    /// > 0 inside `()`/`[]`: newlines are insignificant.
    nl_depth: u32,
    loop_depth: u32,
    frames: Vec<LFrame>,
    /// `frames.len()` at each enclosing `match` arm block, to tell a `$` written in an arm's
    /// `{...}` (a block, mistaken for a lambda) from one in a lambda inside it.
    arm_blocks: Vec<usize>,
    names: Interner,
    errors: Vec<Diag>,
}

fn mk(kind: ExprKind, span: Span) -> Expr {
    Expr { kind, span }
}

/// Binary operator tokens with their level and associativity (right = true).
fn binop(t: &Tok) -> Option<(BinOp, u8, bool)> {
    Some(match t {
        Tok::Or => (BinOp::Or, LVL_OR, false),
        Tok::And => (BinOp::And, LVL_AND, false),
        Tok::EqEq => (BinOp::Eq, LVL_CMP, false),
        Tok::NotEq => (BinOp::Ne, LVL_CMP, false),
        Tok::Lt => (BinOp::Lt, LVL_CMP, false),
        Tok::Le => (BinOp::Le, LVL_CMP, false),
        Tok::Gt => (BinOp::Gt, LVL_CMP, false),
        Tok::Ge => (BinOp::Ge, LVL_CMP, false),
        Tok::In => (BinOp::In, LVL_CMP, false),
        Tok::Coalesce => (BinOp::Coalesce, LVL_COALESCE, true),
        Tok::Pipe => (BinOp::BitOr, 7, false),
        Tok::Caret => (BinOp::BitXor, 8, false),
        Tok::Amp => (BinOp::BitAnd, 9, false),
        Tok::Shl => (BinOp::Shl, LVL_SHIFT, false),
        Tok::Shr => (BinOp::Shr, LVL_SHIFT, false),
        Tok::Plus => (BinOp::Add, LVL_ADD, false),
        Tok::Minus => (BinOp::Sub, LVL_ADD, false),
        Tok::Star => (BinOp::Mul, LVL_MUL, false),
        Tok::Slash => (BinOp::Div, LVL_MUL, false),
        Tok::SlashSlash => (BinOp::FDiv, LVL_MUL, false),
        Tok::Percent => (BinOp::Rem, LVL_MUL, false),
        Tok::StarStar => (BinOp::Pow, LVL_POW, true),
        _ => return None,
    })
}

fn starts_expr(t: &Tok) -> bool {
    matches!(
        t,
        Tok::Int(_)
            | Tok::Big(_)
            | Tok::Float(_)
            | Tok::Str(_)
            | Tok::Ident(_)
            | Tok::Param(_)
            | Tok::Input
            | Tok::True
            | Tok::False
            | Tok::Nil
            | Tok::LParen
            | Tok::LBracket
            | Tok::Minus
            | Tok::Not
            | Tok::If
            | Tok::Match
    )
}

impl Parser<'_> {
    // ---- token access ----

    /// Index of the next significant token.
    fn idx(&self) -> usize {
        let mut i = self.pos;
        if self.nl_depth > 0 {
            while self.toks[i].kind == Tok::Newline {
                i += 1;
            }
        }
        i
    }

    fn peek(&self) -> &Tok {
        &self.toks[self.idx()].kind
    }

    fn peek_span(&self) -> Span {
        self.toks[self.idx()].span
    }

    fn next(&mut self) -> Token {
        let i = self.idx();
        if self.toks[i].kind != Tok::Eof {
            self.pos = i + 1;
        } else {
            self.pos = i;
        }
        self.toks[i].clone()
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == t {
            self.next();
            true
        } else {
            false
        }
    }

    fn skip_newlines(&mut self) {
        while self.toks[self.pos].kind == Tok::Newline {
            self.pos += 1;
        }
    }

    fn intern(&mut self, s: &str) -> Name {
        self.names.intern(s)
    }

    fn record_use(&mut self, n: &Name) {
        for f in &mut self.frames {
            if !f.uses.iter().any(|u| u == n) {
                f.uses.push(n.clone());
            }
        }
    }

    /// The offending token for "expected X, found Y": a newline when one was skipped over.
    fn found(&self) -> (String, Span) {
        let i = self.idx();
        if i > self.pos {
            ("newline".into(), self.toks[self.pos].span)
        } else {
            (self.toks[i].kind.describe(), self.toks[i].span)
        }
    }

    fn expected(&self, what: &str) -> Diag {
        let (found, span) = self.found();
        Diag::new(format!("expected {what}, found {found}"), span)
            .primary_text(format!("expected {what}"))
    }

    fn expect(&mut self, t: &Tok, what: &str) -> PResult<Span> {
        if self.peek() == t {
            Ok(self.next().span)
        } else {
            Err(self.expected(what))
        }
    }

    fn expect_closer(
        &mut self,
        close: Tok,
        open: Span,
        open_ch: &str,
        close_ch: &str,
        commas: bool,
    ) -> PResult<Span> {
        let i = self.idx();
        if self.toks[i].kind == close {
            return Ok(self.next().span);
        }
        let (found, span) = self.found();
        let newline = i > self.pos;
        let (l, c) = line_col(self.src, open.start);
        let mut d = Diag::new(
            format!("expected '{close_ch}' to close '{open_ch}' at {l}:{c}, found {found}"),
            span,
        )
        .primary_text(format!("expected '{close_ch}'"))
        .label(open, format!("'{open_ch}' opened here"));
        if commas && !newline && starts_expr(&self.toks[i].kind) {
            d = d.hint("separate elements with ','");
        }
        Err(d)
    }

    // ---- statements ----

    /// Parses statements until `}` (blocks) or end of file, recording one error per bad statement.
    fn stmts(&mut self, top: bool) -> Vec<Expr> {
        let mut out = Vec::new();
        loop {
            self.nl_depth = 0;
            while matches!(self.toks[self.pos].kind, Tok::Newline | Tok::Semi) {
                self.pos += 1;
            }
            match self.toks[self.pos].kind {
                Tok::Eof => break,
                Tok::RBrace if !top => break,
                _ => {}
            }
            let start = self.pos;
            let (nframes, nloops) = (self.frames.len(), self.loop_depth);
            let r = self.statement().and_then(|e| {
                self.end_of_statement()?;
                Ok(e)
            });
            match r {
                Ok(e) => out.push(e),
                Err(d) => {
                    self.errors.push(d);
                    self.frames.truncate(nframes);
                    self.loop_depth = nloops;
                    self.nl_depth = 0;
                    self.sync();
                    if self.pos == start && self.toks[self.pos].kind != Tok::Eof {
                        self.pos += 1;
                    }
                }
            }
        }
        out
    }

    /// Walks `e`, whose value is discarded when `dropped`, and warns about every dropped value
    /// that cannot have an effect: only calls (they may print) and statements can. Catches the
    /// habit of relying on auto-printing, and debugging leftovers.
    fn dropped(&self, e: &Expr, dropped: bool, out: &mut Vec<Diag>) {
        let block = |b: &Block, dropped: bool, out: &mut Vec<Diag>| {
            let last = b.stmts.len().saturating_sub(1);
            for (i, s) in b.stmts.iter().enumerate() {
                self.dropped(s, dropped || i < last, out);
            }
        };
        match &e.kind {
            ExprKind::If { cond, then, els } => {
                self.dropped(cond, false, out);
                block(then, dropped, out);
                if let Some(x) = els {
                    self.dropped(x, dropped, out);
                }
            }
            ExprKind::Block(b) => block(b, dropped, out),
            ExprKind::Match { subject, arms } => {
                self.dropped(subject, false, out);
                arms.iter().for_each(|a| block(&a.body, dropped, out));
            }
            ExprKind::While { cond, body } => {
                self.dropped(cond, false, out);
                block(body, true, out);
            }
            ExprKind::For { iter, body, .. } => {
                self.dropped(iter, false, out);
                block(body, true, out);
            }
            ExprKind::Lambda(def) => block(&def.body, false, out),
            ExprKind::Call { .. }
            | ExprKind::Assign { .. }
            | ExprKind::Print(_)
            | ExprKind::Dbg(_)
            | ExprKind::Check(_)
            | ExprKind::Break
            | ExprKind::Continue
            | ExprKind::Ret(_) => {
                resolve::children(e, &mut |c| self.dropped(c, false, out));
            }
            _ => {
                if dropped {
                    out.push(self.unused(e));
                }
                resolve::children(e, &mut |c| self.dropped(c, false, out));
            }
        }
    }

    fn unused(&self, e: &Expr) -> Diag {
        let text = &self.src[e.span.start..e.span.end];
        // `2 ** 100.print` prints only `100`: `.` binds tighter than any operator.
        let mut last = e;
        loop {
            last = match &last.kind {
                ExprKind::Binary { rhs, .. } => rhs,
                ExprKind::Ternary(_, _, els) => els,
                ExprKind::Range { end: Some(end), .. } => end,
                _ => break,
            };
        }
        let last_text = &self.src[last.span.start..last.span.end];
        if !std::ptr::eq(last, e)
            && let Some(recv) = last_text.strip_suffix(".print")
            && let Some(whole) = text.strip_suffix(".print")
        {
            return Diag::warning("this value is unused", e.span).hint(format!(
                "`.print` applies only to `{recv}`, as `.` binds tighter than operators: write `({whole}).print`"
            ));
        }
        let hint = if text.contains('\n') {
            "print it with `print(...)` or `....print`".to_string()
        } else {
            // Operators bind looser than `.`, so only they need parentheses for the method form.
            let recv = match e.kind {
                ExprKind::Binary { .. }
                | ExprKind::Unary(..)
                | ExprKind::Ternary(..)
                | ExprKind::Range { .. } => format!("({text})"),
                _ => text.to_string(),
            };
            format!("print it with `print({text})` or `{recv}.print`")
        };
        Diag::warning("this value is unused", e.span).hint(hint)
    }

    fn end_of_statement(&mut self) -> PResult<()> {
        match self.peek() {
            Tok::Newline | Tok::Semi | Tok::Eof | Tok::RBrace => Ok(()),
            _ => Err(self.expected("newline or ';' after the statement")),
        }
    }

    /// Skips to the next statement boundary, balancing brackets; a `}` that closes an
    /// enclosing block stops the skip.
    fn sync(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.toks[self.pos].kind {
                Tok::Eof => return,
                Tok::Newline | Tok::Semi if depth == 0 => return,
                Tok::LParen | Tok::LBracket | Tok::LBrace => depth += 1,
                Tok::RParen | Tok::RBracket => depth = depth.saturating_sub(1),
                Tok::RBrace => {
                    if depth == 0 {
                        return;
                    }
                    depth -= 1;
                }
                _ => {}
            }
            self.pos += 1;
        }
    }

    fn statement(&mut self) -> PResult<Expr> {
        let start = self.peek_span();
        match self.peek() {
            Tok::While => {
                self.next();
                let cond = self.expr()?;
                let body = self.loop_body("while")?;
                let span = start.to(body.span);
                Ok(mk(
                    ExprKind::While {
                        cond: Box::new(cond),
                        body,
                    },
                    span,
                ))
            }
            Tok::For => {
                self.next();
                let pat = self.pattern()?;
                self.expect(&Tok::In, "'in' after the loop pattern")?;
                let iter = self.expr()?;
                let body = self.loop_body("for")?;
                let span = start.to(body.span);
                Ok(mk(
                    ExprKind::For {
                        pat,
                        iter: Box::new(iter),
                        body,
                        scope: 0..0,
                    },
                    span,
                ))
            }
            Tok::At | Tok::AtAt => {
                let (is_dbg, mark) = (
                    *self.peek() == Tok::AtAt,
                    if *self.peek() == Tok::AtAt { "@@" } else { "@" },
                );
                self.next();
                if matches!(
                    self.peek(),
                    Tok::Newline | Tok::Semi | Tok::Eof | Tok::RBrace
                ) {
                    return Err(self.expected(&format!("an expression after `{mark}`")));
                }
                // An assignment is allowed (`@ x = e`); other statement keywords get the
                // natural expression error.
                let x = Box::new(match self.peek() {
                    Tok::At | Tok::AtAt | Tok::Break | Tok::Continue | Tok::Ret => self.expr()?,
                    _ => self.statement()?,
                });
                let span = start.to(x.span);
                Ok(mk(
                    if is_dbg {
                        ExprKind::Dbg(x)
                    } else {
                        ExprKind::Print(x)
                    },
                    span,
                ))
            }
            // Only the ternary uses `?` infix, so a leading one is unambiguous.
            Tok::Question => {
                self.next();
                if matches!(
                    self.peek(),
                    Tok::Newline | Tok::Semi | Tok::Eof | Tok::RBrace
                ) {
                    return Err(self.expected("an expression after `?`"));
                }
                let x = self.expr()?;
                let span = start.to(x.span);
                Ok(mk(ExprKind::Check(Box::new(x)), span))
            }
            Tok::Break | Tok::Continue => {
                let is_break = *self.peek() == Tok::Break;
                let kw = if is_break { "break" } else { "continue" };
                self.next();
                if self.loop_depth == 0 {
                    return Err(Diag::new(format!("`{kw}` outside of a loop"), start).hint(
                        "`break` and `continue` only work directly inside `while` and `for` bodies",
                    ));
                }
                Ok(mk(
                    if is_break {
                        ExprKind::Break
                    } else {
                        ExprKind::Continue
                    },
                    start,
                ))
            }
            Tok::Ret => {
                self.next();
                // `frames` holds the enclosing lambdas (dot lambdas included); empty means top level.
                if self.frames.is_empty() {
                    return Err(Diag::new("`ret` outside of a function", start)
                        .hint("`ret` exits the innermost `{...}` lambda; at the top level there is nothing to return from"));
                }
                if matches!(
                    self.peek(),
                    Tok::Newline | Tok::Semi | Tok::Eof | Tok::RBrace
                ) {
                    return Ok(mk(ExprKind::Ret(None), start));
                }
                let x = self.expr()?;
                let span = start.to(x.span);
                Ok(mk(ExprKind::Ret(Some(Box::new(x))), span))
            }
            _ => {
                let e = self.expr()?;
                let op = match self.peek() {
                    Tok::Eq => None,
                    Tok::PlusEq => Some(BinOp::Add),
                    Tok::MinusEq => Some(BinOp::Sub),
                    Tok::StarEq => Some(BinOp::Mul),
                    Tok::SlashEq => Some(BinOp::Div),
                    Tok::SlashSlashEq => Some(BinOp::FDiv),
                    Tok::PercentEq => Some(BinOp::Rem),
                    Tok::StarStarEq => Some(BinOp::Pow),
                    Tok::CaretEq => Some(BinOp::BitXor),
                    Tok::PipeEq => Some(BinOp::BitOr),
                    Tok::AmpEq => Some(BinOp::BitAnd),
                    Tok::ShlEq => Some(BinOp::Shl),
                    Tok::ShrEq => Some(BinOp::Shr),
                    _ => return Ok(e),
                };
                let op_span = self.next().span;
                self.skip_newlines();
                let target = self.target(e, op.is_some(), op_span)?;
                let mut value = self.expr()?;
                if let (Target::Pattern(Pattern::Name(n, ..)), ExprKind::Lambda(def)) =
                    (&target, &mut value.kind)
                    && let Some(d) = Rc::get_mut(def)
                {
                    d.name = Some(n.clone());
                }
                let span = start.to(value.span);
                Ok(mk(
                    ExprKind::Assign {
                        target,
                        op,
                        value: Box::new(value),
                    },
                    span,
                ))
            }
        }
    }

    fn loop_body(&mut self, kw: &str) -> PResult<Block> {
        self.loop_depth += 1;
        let r = self.block_after(kw);
        self.loop_depth -= 1;
        r
    }

    /// Converts a parsed expression into an assignment target.
    fn target(&mut self, e: Expr, compound: bool, op_span: Span) -> PResult<Target> {
        let span = e.span;
        match e.kind {
            ExprKind::Name(n, _) => {
                if n.starts_with('$') {
                    return Err(Diag::new("cannot assign to an implicit parameter", span));
                }
                Ok(Target::Pattern(if &*n == "_" {
                    Pattern::Wild(span)
                } else {
                    Pattern::Name(n, Var::default(), span)
                }))
            }
            ExprKind::List(_) => {
                if compound {
                    return Err(Diag::new(
                        "compound assignment needs a single name or index target",
                        span,
                    )
                    .label(op_span, "compound operator"));
                }
                Ok(Target::Pattern(self.pattern_from_expr(e)?))
            }
            ExprKind::Index { .. } => {
                let mut indices = Vec::new();
                let mut cur = e;
                loop {
                    match cur.kind {
                        ExprKind::Index { base, index } => {
                            indices.push(*index);
                            cur = *base;
                        }
                        ExprKind::Name(name, _) => {
                            indices.reverse();
                            return Ok(Target::Index {
                                name,
                                var: Var::default(),
                                name_span: cur.span,
                                indices,
                            });
                        }
                        _ => {
                            return Err(Diag::new("invalid assignment target", span)
                                .hint("only `name[i][j] = v` can assign through an index"));
                        }
                    }
                }
            }
            _ => Err(Diag::new("invalid assignment target", span)
                .primary_text("cannot assign to this")
                .hint("assign to a name, a pattern like `[a, b]`, or an index like `xs[i]`")),
        }
    }

    fn pattern_from_expr(&mut self, e: Expr) -> PResult<Pattern> {
        let span = e.span;
        match e.kind {
            ExprKind::Name(n, _) if !n.starts_with('$') => Ok(if &*n == "_" {
                Pattern::Wild(span)
            } else {
                Pattern::Name(n, Var::default(), span)
            }),
            ExprKind::List(items) => Ok(Pattern::List(
                items
                    .into_iter()
                    .map(|i| self.pattern_from_expr(i))
                    .collect::<PResult<_>>()?,
                span,
            )),
            _ => Err(Diag::new("invalid pattern", span)
                .primary_text("expected a name, `_` or `[...]`")
                .hint("patterns are names, `_`, or lists of patterns")),
        }
    }

    // ---- patterns ----

    fn pattern(&mut self) -> PResult<Pattern> {
        let sp = self.peek_span();
        match self.peek().clone() {
            Tok::Ident(n) => {
                self.next();
                Ok(if n == "_" {
                    Pattern::Wild(sp)
                } else {
                    Pattern::Name(self.intern(&n), Var::default(), sp)
                })
            }
            Tok::LBracket => {
                self.next();
                self.nl_depth += 1;
                let r = self.pattern_list(sp);
                self.nl_depth -= 1;
                r
            }
            _ => Err(self.expected("a pattern (name, `_` or `[...]`)")),
        }
    }

    fn pattern_list(&mut self, open: Span) -> PResult<Pattern> {
        let mut ps = Vec::new();
        while *self.peek() != Tok::RBracket {
            ps.push(self.pattern()?);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        let close = self.expect_closer(Tok::RBracket, open, "[", "]", true)?;
        Ok(Pattern::List(ps, open.to(close)))
    }

    /// Lambda header `p, p:` directly after `{`; rewinds and returns `None` if it is not one.
    /// A name followed by `?` and then `,` or `:` is an optional parameter: that shape cannot be
    /// an expression, so errors after it are real header errors. Returns the parameters and how
    /// many of them are required.
    fn try_header(&mut self) -> PResult<Option<(Vec<Pattern>, usize)>> {
        let save = (self.pos, self.errors.len());
        let mut ps = Vec::new();
        let mut first_optional: Option<Span> = None;
        let mut required = 0;
        while let Ok(p) = self.pattern() {
            let optional = *self.peek() == Tok::Question
                && matches!(
                    self.toks.get(self.idx() + 1).map(|t| &t.kind),
                    Some(Tok::Comma | Tok::Colon)
                );
            if optional {
                let q = self.next().span;
                if !matches!(p, Pattern::Name(..)) {
                    return Err(
                        Diag::new("only a plain name can be optional", p.span().to(q))
                            .hint("write `name?`, and destructure it inside the body"),
                    );
                }
                first_optional.get_or_insert(p.span());
            } else if let Some(opt) = first_optional {
                return Err(Diag::new(
                    "a required parameter cannot follow an optional one",
                    p.span(),
                )
                .label(opt, "optional parameter")
                .hint("put the optional parameters (`name?`) last"));
            } else {
                required += 1;
            }
            ps.push(p);
            if self.eat(&Tok::Comma) {
                continue;
            }
            if self.eat(&Tok::Colon) {
                return Ok(Some((ps, required)));
            }
            break;
        }
        self.pos = save.0;
        self.errors.truncate(save.1);
        Ok(None)
    }

    // ---- expressions ----

    fn expr(&mut self) -> PResult<Expr> {
        self.bp(0)
    }

    fn bp(&mut self, min: u8) -> PResult<Expr> {
        let left = self.prefix()?;
        self.infix(left, min)
    }

    fn infix(&mut self, mut left: Expr, min: u8) -> PResult<Expr> {
        loop {
            let tok = self.peek().clone();
            if tok == Tok::Question {
                if min > 1 {
                    break;
                }
                self.next();
                self.skip_newlines();
                let then = self.bp(0)?;
                self.skip_newlines();
                self.expect(&Tok::Colon, "':' in the ternary expression")?;
                self.skip_newlines();
                let els = self.bp(1)?;
                let span = left.span.to(els.span);
                left = mk(
                    ExprKind::Ternary(Box::new(left), Box::new(then), Box::new(els)),
                    span,
                );
                continue;
            }
            let op_span = self.peek_span();
            if matches!(tok, Tok::DotDot | Tok::DotDotEq) {
                if LVL_RANGE < min {
                    break;
                }
                self.next();
                let inclusive = tok == Tok::DotDotEq;
                let end = if inclusive || starts_expr(self.peek()) {
                    self.skip_newlines();
                    Some(Box::new(self.bp(LVL_SHIFT)?))
                } else {
                    None
                };
                let span = left
                    .span
                    .to(end.as_ref().map(|e| e.span).unwrap_or(op_span));
                left = mk(
                    ExprKind::Range {
                        start: Box::new(left),
                        end,
                        inclusive,
                    },
                    span,
                );
                if matches!(self.peek(), Tok::DotDot | Tok::DotDotEq) {
                    return Err(Diag::new("ranges cannot be chained", self.peek_span())
                        .hint("parenthesize one side: `(a..b)`"));
                }
                continue;
            }
            let Some((op, lvl, right)) = self.peek_binop() else {
                break;
            };
            if lvl < min {
                break;
            }
            left = self.binary(left, op, lvl, right)?;
            if lvl == LVL_CMP && self.peek_binop().is_some_and(|b| b.1 == LVL_CMP) {
                return Err(
                    Diag::new("comparison operators cannot be chained", self.peek_span())
                        .hint("combine comparisons with `and`: `a < b and b < c`"),
                );
            }
        }
        Ok(left)
    }

    /// The binary operator at the cursor, including the two-token `not in`.
    fn peek_binop(&self) -> Option<(BinOp, u8, bool)> {
        let tok = self.peek();
        if *tok == Tok::Not
            && self
                .toks
                .get(self.idx() + 1)
                .is_some_and(|t| t.kind == Tok::In)
        {
            return Some((BinOp::NotIn, LVL_CMP, false));
        }
        binop(tok)
    }

    /// Consumes the operator at the cursor and its right operand.
    fn binary(&mut self, left: Expr, op: BinOp, lvl: u8, right: bool) -> PResult<Expr> {
        let mut op_span = self.next().span;
        if op == BinOp::NotIn {
            op_span = op_span.to(self.next().span);
        }
        self.skip_newlines();
        let rhs = self.bp(if right { lvl } else { lvl + 1 })?;
        let span = left.span.to(rhs.span);
        Ok(mk(
            ExprKind::Binary {
                op,
                lhs: Box::new(left),
                rhs: Box::new(rhs),
                op_span,
            },
            span,
        ))
    }

    fn prefix(&mut self) -> PResult<Expr> {
        let sp = self.peek_span();
        match self.peek() {
            Tok::Minus => {
                self.next();
                self.skip_newlines();
                let x = self.bp(LVL_POW)?;
                let span = sp.to(x.span);
                Ok(match x.kind {
                    ExprKind::Int(n) if n.checked_neg().is_some() => mk(ExprKind::Int(-n), span),
                    ExprKind::Float(n) => mk(ExprKind::Float(-n), span),
                    _ => mk(ExprKind::Unary(UnOp::Neg, Box::new(x)), span),
                })
            }
            Tok::Not => {
                self.next();
                self.skip_newlines();
                let x = self.bp(LVL_CMP)?;
                let span = sp.to(x.span);
                Ok(mk(ExprKind::Unary(UnOp::Not, Box::new(x)), span))
            }
            Tok::Dot => self.dot_lambda(),
            _ => {
                let p = self.primary()?;
                self.postfix(p)
            }
        }
    }

    fn name_expr(&mut self, s: &str, span: Span) -> Expr {
        let n = self.intern(s);
        self.record_use(&n);
        mk(ExprKind::Name(n, Var::default()), span)
    }

    fn primary(&mut self) -> PResult<Expr> {
        let t = self.peek().clone();
        let sp = self.peek_span();
        match t {
            Tok::Int(n) => {
                self.next();
                Ok(mk(ExprKind::Int(n), sp))
            }
            Tok::Big(n) => {
                self.next();
                Ok(mk(ExprKind::Big(Rc::new(n)), sp))
            }
            Tok::Float(n) => {
                self.next();
                Ok(mk(ExprKind::Float(n), sp))
            }
            Tok::True | Tok::False => {
                self.next();
                Ok(mk(ExprKind::Bool(t == Tok::True), sp))
            }
            Tok::Nil => {
                self.next();
                Ok(mk(ExprKind::Nil, sp))
            }
            Tok::Input => {
                self.next();
                Ok(mk(ExprKind::Input, sp))
            }
            Tok::Ident(s) => {
                self.next();
                Ok(self.name_expr(&s, sp))
            }
            Tok::Param(n) => {
                self.next();
                let arm_hint = (self.arm_blocks.last() == Some(&self.frames.len()))
                    .then_some("a match arm's `{...}` is a block, not a lambda: write `({...})` to give a lambda");
                match self.frames.last_mut() {
                    None => Err(Diag::new("`$` outside of a lambda", sp).hint(arm_hint.unwrap_or(
                        "`$` is the implicit parameter of `{...}` and leading-dot lambdas; `$$` is the input",
                    ))),
                    Some(f) if f.explicit => Err(Diag::new("`$` in a lambda with named parameters", sp)
                        .hint(arm_hint.unwrap_or("use the parameter names, or drop the header to use `$`"))),
                    Some(f) => {
                        f.max_param = f.max_param.max(n);
                        let n = self.intern(&format!("${n}"));
                        Ok(mk(ExprKind::Name(n, Var::default()), sp))
                    }
                }
            }
            Tok::Str(parts) => {
                self.next();
                self.string(parts, sp)
            }
            Tok::LParen => {
                self.next();
                self.nl_depth += 1;
                let r = self.group(sp);
                self.nl_depth -= 1;
                r
            }
            Tok::LBracket => {
                self.next();
                self.nl_depth += 1;
                let r = self.bracket(sp);
                self.nl_depth -= 1;
                r
            }
            // A set literal is `&[` with no gap; the lexer has no `&[` token because `&` is also
            // the infix operator, so only this prefix position reads the pair as one.
            Tok::Amp => {
                let i = self.idx();
                let open = self.toks[i + 1].clone();
                if open.kind != Tok::LBracket || open.span.start != sp.end {
                    return Err(self
                        .expected("an expression")
                        .hint("a set literal is `&[...]`, with no space between `&` and `[`"));
                }
                self.next();
                self.next();
                self.nl_depth += 1;
                let r = self.set(sp.to(open.span));
                self.nl_depth -= 1;
                r
            }
            Tok::LBrace => self.lambda(),
            Tok::If => self.if_expr(),
            Tok::Match => self.match_expr(),
            Tok::While | Tok::For | Tok::Break | Tok::Continue | Tok::Ret => Err(Diag::new(
                format!("{} is a statement, not an expression", t.describe()),
                sp,
            )
            .hint("loops, `break`, `continue` and `ret` can only appear as statements")),
            Tok::Else => Err(Diag::new("unexpected 'else'", sp)
                .primary_text("no `if` to attach to")
                .hint("`else` must follow the closing `}` of an `if`")),
            // A range without a start counts from 0: `..5` is `0..5`, and `xs[..k]` slices from the start.
            Tok::DotDot | Tok::DotDotEq => {
                let zero = mk(ExprKind::Int(0), sp);
                self.infix(zero, LVL_RANGE)
            }
            _ => Err(self.expected("an expression")),
        }
    }

    fn string(&mut self, parts: Vec<StrPart>, sp: Span) -> PResult<Expr> {
        let mut out = Vec::new();
        for part in parts {
            match part {
                StrPart::Lit(s) => out.push(StrPiece::Lit(s)),
                StrPart::Interp(toks) => {
                    let saved_toks = std::mem::replace(&mut self.toks, toks);
                    let saved_pos = std::mem::replace(&mut self.pos, 0);
                    let saved_nl = std::mem::replace(&mut self.nl_depth, 1);
                    let r = self.expr().and_then(|e| {
                        if *self.peek() == Tok::Eof {
                            Ok(e)
                        } else {
                            Err(self.expected("'}' after the interpolated expression"))
                        }
                    });
                    self.toks = saved_toks;
                    self.pos = saved_pos;
                    self.nl_depth = saved_nl;
                    out.push(StrPiece::Expr(r?));
                }
            }
        }
        Ok(mk(ExprKind::Str(out), sp))
    }

    fn group(&mut self, open: Span) -> PResult<Expr> {
        let e = self.expr()?;
        let close = self.expect_closer(Tok::RParen, open, "(", ")", false)?;
        Ok(Expr {
            span: open.to(close),
            ..e
        })
    }

    /// Comma-separated expressions up to `close`.
    fn items(
        &mut self,
        close: Tok,
        open: Span,
        open_ch: &str,
        close_ch: &str,
    ) -> PResult<(Vec<Expr>, Span)> {
        let mut items = Vec::new();
        while *self.peek() != close && *self.peek() != Tok::Eof {
            items.push(self.expr()?);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        let end = self.expect_closer(close, open, open_ch, close_ch, true)?;
        Ok((items, end))
    }

    fn set(&mut self, open: Span) -> PResult<Expr> {
        let (items, end) = self.items(Tok::RBracket, open, "&[", "]")?;
        Ok(mk(ExprKind::Set(items), open.to(end)))
    }

    /// `[...]`: list, dict, `[:]` or `[:default]`.
    fn bracket(&mut self, open: Span) -> PResult<Expr> {
        if self.eat(&Tok::Colon) {
            let default = if *self.peek() == Tok::RBracket {
                None
            } else {
                Some(Box::new(self.expr()?))
            };
            let end = self.expect_closer(Tok::RBracket, open, "[", "]", false)?;
            return Ok(mk(
                ExprKind::Dict {
                    entries: Vec::new(),
                    default,
                },
                open.to(end),
            ));
        }
        if *self.peek() == Tok::RBracket {
            let end = self.next().span;
            return Ok(mk(ExprKind::List(Vec::new()), open.to(end)));
        }
        let first = self.expr()?;
        if *self.peek() != Tok::Colon {
            let mut items = vec![first];
            if self.eat(&Tok::Comma) {
                let (rest, end) = self.items(Tok::RBracket, open, "[", "]")?;
                items.extend(rest);
                return Ok(mk(ExprKind::List(items), open.to(end)));
            }
            let end = self.expect_closer(Tok::RBracket, open, "[", "]", true)?;
            return Ok(mk(ExprKind::List(items), open.to(end)));
        }
        let mut entries = Vec::new();
        let mut key = first;
        loop {
            self.expect(&Tok::Colon, "':' between key and value")?;
            let value = self.expr()?;
            entries.push((key, value));
            if !self.eat(&Tok::Comma) || *self.peek() == Tok::RBracket {
                break;
            }
            key = self.expr()?;
        }
        let end = self.expect_closer(Tok::RBracket, open, "[", "]", true)?;
        Ok(mk(
            ExprKind::Dict {
                entries,
                default: None,
            },
            open.to(end),
        ))
    }

    fn postfix(&mut self, mut left: Expr) -> PResult<Expr> {
        loop {
            match self.peek() {
                Tok::LParen => {
                    let open = self.next().span;
                    self.nl_depth += 1;
                    let r = self.items(Tok::RParen, open, "(", ")");
                    self.nl_depth -= 1;
                    let (args, end) = r?;
                    let span = left.span.to(end);
                    left = mk(
                        ExprKind::Call {
                            callee: Box::new(left),
                            args,
                        },
                        span,
                    );
                }
                Tok::LBracket => {
                    let open = self.next().span;
                    self.nl_depth += 1;
                    let r = self.expr().and_then(|i| {
                        let end = self.expect_closer(Tok::RBracket, open, "[", "]", false)?;
                        Ok((i, end))
                    });
                    self.nl_depth -= 1;
                    let (index, end) = r?;
                    let span = left.span.to(end);
                    left = mk(
                        ExprKind::Index {
                            base: Box::new(left),
                            index: Box::new(index),
                        },
                        span,
                    );
                }
                Tok::Dot => {
                    self.next();
                    left = self.member(left)?;
                }
                Tok::Newline => {
                    // A line starting with `.` continues the previous expression.
                    let mut i = self.pos;
                    while self.toks[i].kind == Tok::Newline {
                        i += 1;
                    }
                    if self.toks[i].kind == Tok::Dot {
                        self.pos = i;
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }
        Ok(left)
    }

    /// After `recv.`: `name`, `name(args)` or `{lambda}`, all desugared to calls.
    fn member(&mut self, recv: Expr) -> PResult<Expr> {
        let sp = self.peek_span();
        match self.peek().clone() {
            Tok::Ident(n) => {
                self.next();
                let callee = self.name_expr(&n, sp);
                let mut args = vec![recv];
                let mut end = sp;
                if *self.peek() == Tok::LParen {
                    let open = self.next().span;
                    self.nl_depth += 1;
                    let r = self.items(Tok::RParen, open, "(", ")");
                    self.nl_depth -= 1;
                    let (rest, e) = r?;
                    args.extend(rest);
                    end = e;
                }
                let span = args[0].span.to(end);
                Ok(mk(
                    ExprKind::Call {
                        callee: Box::new(callee),
                        args,
                    },
                    span,
                ))
            }
            Tok::LBrace => {
                let f = self.lambda()?;
                let span = recv.span.to(f.span);
                Ok(mk(
                    ExprKind::Call {
                        callee: Box::new(f),
                        args: vec![recv],
                    },
                    span,
                ))
            }
            _ => Err(self.expected("a method name or '{' after '.'")),
        }
    }

    // ---- lambdas ----

    fn finish_lambda(
        &mut self,
        params: Vec<Pattern>,
        required: usize,
        stmts: Vec<Expr>,
        span: Span,
        frame: LFrame,
    ) -> Expr {
        let def = LambdaDef {
            params,
            required,
            body: Block {
                stmts,
                span,
                scope: 0..0,
            },
            name: None,
            uses: frame.uses,
            frame: FrameInfo::default(),
            captures: Vec::new(),
            span,
            code: Default::default(),
        };
        mk(ExprKind::Lambda(Rc::new(def)), span)
    }

    fn implicit_params(&mut self, n: u32, span: Span) -> Vec<Pattern> {
        (1..=n)
            .map(|i| Pattern::Name(self.intern(&format!("${i}")), Var::default(), span))
            .collect()
    }

    fn lambda(&mut self) -> PResult<Expr> {
        let open = self.next().span;
        let saved_nl = std::mem::replace(&mut self.nl_depth, 0);
        let saved_loop = std::mem::replace(&mut self.loop_depth, 0);
        self.skip_newlines();
        let header = match self.try_header() {
            Ok(h) => h,
            Err(e) => {
                self.nl_depth = saved_nl;
                self.loop_depth = saved_loop;
                // Skip the rest of the lambda so its closing `}` is not reported again.
                let mut depth = 1;
                while depth > 0 && self.toks[self.pos].kind != Tok::Eof {
                    match self.toks[self.pos].kind {
                        Tok::LBrace => depth += 1,
                        Tok::RBrace => depth -= 1,
                        _ => {}
                    }
                    self.pos += 1;
                }
                return Err(e);
            }
        };
        self.frames.push(LFrame {
            explicit: header.is_some(),
            max_param: 0,
            uses: Vec::new(),
        });
        let stmts = self.stmts(false);
        let frame = self.frames.pop().unwrap();
        self.nl_depth = saved_nl;
        self.loop_depth = saved_loop;
        let close = self.expect_closer(Tok::RBrace, open, "{", "}", false)?;
        let span = open.to(close);
        let (params, required) = match header {
            Some(h) => h,
            None => {
                let ps = self.implicit_params(frame.max_param, span);
                let n = ps.len();
                (ps, n)
            }
        };
        Ok(self.finish_lambda(params, required, stmts, span, frame))
    }

    /// `.ints.sum`, `.[1]`, `.*2`, `.len > 3`, `.+`: a lambda over `$` covering a postfix chain and at
    /// most one binary operation.
    fn dot_lambda(&mut self) -> PResult<Expr> {
        let dot_idx = self.idx();
        let dot_span = self.toks[dot_idx].span;
        let saved_loop = std::mem::replace(&mut self.loop_depth, 0);
        self.frames.push(LFrame {
            explicit: false,
            max_param: 1,
            uses: Vec::new(),
        });
        let r = self.dot_lambda_body(dot_idx, dot_span);
        let frame = self.frames.pop().unwrap();
        self.loop_depth = saved_loop;
        let (body, end) = r?;
        let span = dot_span.to(end);
        let more =
            self.peek_binop().is_some() || matches!(self.peek(), Tok::DotDot | Tok::DotDotEq);
        if more {
            // `.` becomes `$` so the hint shows the lambda's own text in `{...}` form; a method
            // chain (`.len`) keeps its dot.
            let tail = &self.src[span.start + 1..span.end];
            let text = if tail.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '{') {
                format!("$.{tail}")
            } else {
                format!("${tail}")
            };
            let op = &self.src[self.peek_span().start..self.peek_span().end];
            return Err(
                Diag::new("a `.` lambda covers a single operation", self.peek_span())
                    .label(span, "this lambda ends here")
                    .hint(format!(
                        "write the whole expression in `{{...}}` form: `{{{text} {op} ...}}`"
                    )),
            );
        }
        let params = self.implicit_params(frame.max_param, dot_span);
        let required = params.len();
        Ok(self.finish_lambda(params, required, vec![body], span, frame))
    }

    fn dot_lambda_body(&mut self, dot_idx: usize, dot_span: Span) -> PResult<(Expr, Span)> {
        let arg = self.intern("$1");
        let mut left = mk(ExprKind::Name(arg, Var::default()), dot_span);
        let after = self.toks.get(dot_idx + 1).map(|t| t.kind.clone());
        match after {
            Some(Tok::Ident(_) | Tok::LBrace) => self.pos = dot_idx,
            _ => self.pos = dot_idx + 1,
        }
        // An operator with no right operand is a two-argument function.
        let tok = self.peek().clone();
        if let Some((op, ..)) = binop(&tok)
            && matches!(
                self.toks.get(self.idx() + 1).map(|t| &t.kind),
                Some(
                    Tok::RParen
                        | Tok::RBracket
                        | Tok::RBrace
                        | Tok::Comma
                        | Tok::Newline
                        | Tok::Semi
                        | Tok::Eof
                )
            )
        {
            let op_span = self.next().span;
            self.frames.last_mut().unwrap().max_param = 2;
            let n2 = self.intern("$2");
            let rhs = mk(ExprKind::Name(n2, Var::default()), op_span);
            let span = dot_span.to(op_span);
            left = mk(
                ExprKind::Binary {
                    op,
                    lhs: Box::new(left),
                    rhs: Box::new(rhs),
                    op_span,
                },
                span,
            );
        }
        let left = self.postfix(left)?;
        let body = match self.peek_binop() {
            Some((op, lvl, right)) => self.binary(left, op, lvl, right)?,
            None => left,
        };
        let end = body.span;
        Ok((body, end))
    }

    // ---- if / blocks ----

    fn if_expr(&mut self) -> PResult<Expr> {
        let kw = self.next().span;
        let cond = self.expr()?;
        let then = self.block_after("if")?;
        let mut end = then.span;
        // `else` may start the next line: `}` newline `else` is a common style, and a line
        // starting with `else` has no other meaning.
        let mut i = self.pos;
        while self.toks[i].kind == Tok::Newline {
            i += 1;
        }
        if self.toks[i].kind == Tok::Else {
            self.pos = i;
        }
        let els = if *self.peek() == Tok::Else {
            self.next();
            let e = if *self.peek() == Tok::If {
                self.if_expr()?
            } else {
                let b = self.block_after("else")?;
                let span = b.span;
                mk(ExprKind::Block(b), span)
            };
            end = e.span;
            Some(Box::new(e))
        } else {
            None
        };
        Ok(mk(
            ExprKind::If {
                cond: Box::new(cond),
                then,
                els,
            },
            kw.to(end),
        ))
    }

    // ---- match ----

    fn match_expr(&mut self) -> PResult<Expr> {
        let kw = self.next().span;
        let subject = self.expr()?;
        if *self.peek() != Tok::LBrace {
            return Err(self.expected("'{' after the match value"));
        }
        let open = self.next().span;
        let saved = std::mem::replace(&mut self.nl_depth, 0);
        let arms = self.arms();
        self.nl_depth = saved;
        let arms = arms?;
        let close = self.expect_closer(Tok::RBrace, open, "{", "}", false)?;
        Ok(mk(
            ExprKind::Match {
                subject: Box::new(subject),
                arms,
            },
            kw.to(close),
        ))
    }

    /// The arms of a `match`, up to its closing `}`.
    fn arms(&mut self) -> PResult<Vec<Arm>> {
        let mut arms = Vec::new();
        loop {
            while matches!(self.peek(), Tok::Newline | Tok::Semi) {
                self.next();
            }
            if matches!(self.peek(), Tok::RBrace | Tok::Eof) {
                return Ok(arms);
            }
            let pat = self.match_pattern(&mut Vec::new())?;
            self.expect(&Tok::Colon, "':' after the arm pattern")?;
            // `{` opens the arm's block: an arm never evaluates to a lambda literal.
            let body = if *self.peek() == Tok::LBrace {
                self.arm_blocks.push(self.frames.len());
                let body = self.block_after("arm pattern");
                self.arm_blocks.pop();
                body?
            } else {
                let stmt = self.statement()?;
                Block {
                    span: stmt.span,
                    stmts: vec![stmt],
                    scope: 0..0,
                }
            };
            arms.push(Arm {
                pat,
                body,
                scope: 0..0,
            });
            if !matches!(self.peek(), Tok::Newline | Tok::Semi | Tok::RBrace) {
                return Err(self.expected("newline or ';' after the arm"));
            }
        }
    }

    /// A pattern of a `match` arm: also literals, and names repeated from `seen` (the names
    /// bound earlier in the pattern), which must match equal values.
    fn match_pattern(&mut self, seen: &mut Vec<u32>) -> PResult<Pattern> {
        let sp = self.peek_span();
        let lit = |p: &mut Self, v| {
            p.next();
            Ok(Pattern::Lit(v, sp))
        };
        match self.peek().clone() {
            Tok::Ident(n) if n == "_" => {
                self.next();
                Ok(Pattern::Wild(sp))
            }
            Tok::Ident(n) => {
                self.next();
                let n = self.intern(&n);
                Ok(if seen.contains(&n.id) {
                    Pattern::Same(n, Var::default(), sp)
                } else {
                    seen.push(n.id);
                    Pattern::Name(n, Var::default(), sp)
                })
            }
            Tok::LBracket => {
                self.next();
                self.nl_depth += 1;
                let r = self.match_pattern_list(sp, seen);
                self.nl_depth -= 1;
                r
            }
            Tok::Int(n) => lit(self, Value::Int(n)),
            Tok::Big(n) => lit(self, Value::big(n)),
            Tok::Float(n) => lit(self, Value::Float(n)),
            Tok::True => lit(self, Value::Bool(true)),
            Tok::False => lit(self, Value::Bool(false)),
            Tok::Nil => lit(self, Value::Nil),
            Tok::Str(parts) => match parts.as_slice() {
                [] => lit(self, Value::str("")),
                [StrPart::Lit(s)] => lit(self, Value::str(s.as_str())),
                // Reported in place, so that the rest of the `match` still parses.
                _ => {
                    self.errors
                        .push(Diag::new("a pattern string cannot interpolate", sp).hint(
                            "match a plain string, or bind a name and compare it in the arm",
                        ));
                    lit(self, Value::Nil)
                }
            },
            Tok::Minus => {
                let i = self.idx();
                let v = match &self.toks[i + 1].kind {
                    Tok::Int(n) => Value::Int(-n),
                    Tok::Big(n) => Value::big(-n),
                    Tok::Float(n) => Value::Float(-n),
                    _ => return Err(self.expected("a pattern (name, `_`, literal or `[...]`)")),
                };
                self.next();
                let end = self.next().span;
                Ok(Pattern::Lit(v, sp.to(end)))
            }
            _ => Err(self.expected("a pattern (name, `_`, literal or `[...]`)")),
        }
    }

    fn match_pattern_list(&mut self, open: Span, seen: &mut Vec<u32>) -> PResult<Pattern> {
        let mut ps = Vec::new();
        while *self.peek() != Tok::RBracket {
            ps.push(self.match_pattern(seen)?);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        let close = self.expect_closer(Tok::RBracket, open, "[", "]", true)?;
        Ok(Pattern::List(ps, open.to(close)))
    }

    /// The `{...}` block following a condition (or `else`).
    fn block_after(&mut self, kw: &str) -> PResult<Block> {
        if *self.peek() != Tok::LBrace {
            let what = if kw == "else" {
                "'{' or 'if' after 'else'".to_string()
            } else {
                format!("'{{' after the {kw} condition")
            };
            let mut d = self.expected(&what);
            if *self.peek() == Tok::Eq {
                d = d.hint("`=` assigns; use `==` to compare");
            }
            return Err(d);
        }
        let open = self.next().span;
        let saved = std::mem::replace(&mut self.nl_depth, 0);
        let stmts = self.stmts(false);
        self.nl_depth = saved;
        let close = self.expect_closer(Tok::RBrace, open, "{", "}", false)?;
        Ok(Block {
            stmts,
            span: open.to(close),
            scope: 0..0,
        })
    }
}
