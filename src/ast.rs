//! Syntax tree. Method calls and `a.{...}` are desugared to plain calls by the parser.

use std::{collections::HashMap, fmt, ops::Range, rc::Rc};

use num_bigint::BigInt;

use crate::{
    compile::CodeCell,
    diag::{Diag, Span},
    value::Value,
};

/// An identifier interned by the parser: equal names share one `id`, which the evaluator uses as
/// a variable slot. Ids below the builtin count are the builtins, in registry order.
#[derive(Clone)]
pub struct Name {
    pub id: u32,
    text: Rc<str>,
}

impl std::ops::Deref for Name {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:?}", &*self.text)
    }
}

impl PartialEq for Name {
    fn eq(&self, o: &Name) -> bool {
        self.id == o.id
    }
}

impl Eq for Name {}

/// Maps identifier text to `Name`s, seeded with the builtin names.
pub struct Interner {
    ids: HashMap<Rc<str>, Name>,
    names: Vec<Name>,
}

impl Default for Interner {
    fn default() -> Interner {
        let mut i = Interner {
            ids: HashMap::new(),
            names: Vec::new(),
        };
        for b in crate::builtins::all() {
            i.intern(b.name);
        }
        i
    }
}

impl Interner {
    pub fn intern(&mut self, s: &str) -> Name {
        if let Some(n) = self.ids.get(s) {
            return n.clone();
        }
        let text: Rc<str> = Rc::from(s);
        let n = Name {
            id: self.names.len() as u32,
            text: text.clone(),
        };
        self.ids.insert(text, n.clone());
        self.names.push(n.clone());
        n
    }

    /// Every interned name, indexed by id.
    pub fn into_names(self) -> Rc<[Name]> {
        self.names.into()
    }
}

/// The frame slots that may hold a name at one occurrence, innermost scope first (`resolve.rs`).
/// Empty: no slot can, so the name is a global (or builtin).
#[derive(Clone, Debug, Default)]
pub struct Var(pub Box<[u32]>);

/// The slots of one call frame (or of the script's own frame): the name each one holds.
#[derive(Debug, Default)]
pub struct FrameInfo {
    pub slot_names: Rc<[u32]>,
    /// Per slot, whether an anonymous lambda may share it (see `eval::Frame::cells`); empty
    /// when none is.
    pub shared: Box<[bool]>,
}

#[derive(Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug)]
pub struct Block {
    pub stmts: Vec<Expr>,
    pub span: Span,
    /// The slots of the names this block declares itself, cleared when it is left.
    pub scope: Range<u32>,
}

#[derive(Debug)]
pub enum StrPiece {
    Lit(String),
    Expr(Expr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    /// `/`: floor division on integers.
    Div,
    /// `//`: float division.
    FDiv,
    Rem,
    Pow,
    BitOr,
    BitAnd,
    BitXor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    In,
    NotIn,
    And,
    Or,
    Coalesce,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::FDiv => "//",
            BinOp::Rem => "%",
            BinOp::Pow => "**",
            BinOp::BitOr => "|",
            BinOp::BitAnd => "&",
            BinOp::BitXor => "^",
            BinOp::Shl => "<<",
            BinOp::Shr => ">>",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::In => "in",
            BinOp::NotIn => "not in",
            BinOp::And => "and",
            BinOp::Or => "or",
            BinOp::Coalesce => "??",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Pattern {
    Name(Name, Var, Span),
    Wild(Span),
    List(Vec<Pattern>, Span),
    /// A literal in a `match` arm: matches an equal value.
    Lit(Value, Span),
    /// A name repeated in a `match` arm: matches a value equal to its first binding.
    Same(Name, Var, Span),
}

impl Pattern {
    pub fn span(&self) -> Span {
        match self {
            Pattern::Name(_, _, s)
            | Pattern::Wild(s)
            | Pattern::List(_, s)
            | Pattern::Lit(_, s)
            | Pattern::Same(_, _, s) => *s,
        }
    }
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Pattern::Name(n, ..) | Pattern::Same(n, ..) => write!(f, "{n}"),
            Pattern::Lit(v, _) => f.write_str(&v.preview()),
            Pattern::Wild(_) => write!(f, "_"),
            Pattern::List(ps, _) => {
                write!(f, "[")?;
                for (i, p) in ps.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{p}")?;
                }
                write!(f, "]")
            }
        }
    }
}

/// A `match` arm: `pat: body`.
#[derive(Debug)]
pub struct Arm {
    pub pat: Pattern,
    pub body: Block,
    /// The slots of the pattern's names, cleared after the arm is tried.
    pub scope: Range<u32>,
}

#[derive(Debug)]
pub enum Target {
    Pattern(Pattern),
    /// `name[i][j] = v`
    Index {
        name: Name,
        var: Var,
        name_span: Span,
        indices: Vec<Expr>,
    },
}

#[derive(Debug)]
pub struct LambdaDef {
    pub params: Vec<Pattern>,
    /// How many leading parameters are required; the rest (`name?`) default to nil.
    pub required: usize,
    pub body: Block,
    /// Set when the lambda is directly assigned to a name; used in traces and hints.
    pub name: Option<Name>,
    /// Every name the body mentions (nested lambdas included): the capture candidates.
    pub uses: Vec<Name>,
    /// The slots of a call's frame.
    pub frame: FrameInfo,
    /// Captured names, filled when the lambda is created.
    pub captures: Vec<Capture>,
    pub span: Span,
    /// The compiled body, built on the first call.
    pub code: CodeCell,
}

/// A name a lambda captures from its creator (`resolve.rs`).
#[derive(Debug)]
pub struct Capture {
    /// The callee's slot.
    pub dest: u32,
    /// The creator's slots that may hold the variable.
    pub src: Var,
    /// Shared with an anonymous lambda (a cell) rather than copied.
    pub shared: bool,
}

#[derive(Debug)]
pub enum ExprKind {
    Nil,
    Bool(bool),
    Int(i64),
    /// Integer literal beyond i64.
    Big(Rc<BigInt>),
    Float(f64),
    Str(Vec<StrPiece>),
    Name(Name, Var),
    /// `$$`
    Input,
    List(Vec<Expr>),
    Dict {
        entries: Vec<(Expr, Expr)>,
        default: Option<Box<Expr>>,
    },
    Set(Vec<Expr>),
    Unary(UnOp, Box<Expr>),
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        op_span: Span,
    },
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    Range {
        start: Box<Expr>,
        end: Option<Box<Expr>>,
        inclusive: bool,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    Lambda(Rc<LambdaDef>),
    If {
        cond: Box<Expr>,
        then: Block,
        /// Another `If` or a `Block`.
        els: Option<Box<Expr>>,
    },
    Block(Block),
    Match {
        subject: Box<Expr>,
        arms: Vec<Arm>,
    },
    While {
        cond: Box<Expr>,
        body: Block,
    },
    For {
        pat: Pattern,
        iter: Box<Expr>,
        body: Block,
        /// The slots of the loop pattern's names, cleared after each iteration.
        scope: Range<u32>,
    },
    Break,
    Continue,
    /// `ret e`: exits the innermost lambda with `e` (nil when bare).
    Ret(Option<Box<Expr>>),
    /// `@ e`: prints `e` like `print(e)`; kept out of the call path.
    Print(Box<Expr>),
    /// `@@ e`: writes `e` like `dbg(e)` (line of the statement) and evaluates to nil.
    Dbg(Box<Expr>),
    /// `? e`: a non-fatal assertion; a falsy `e` reports a diagnostic and the script goes on.
    Check(Box<Expr>),
    Assign {
        target: Target,
        op: Option<BinOp>,
        value: Box<Expr>,
    },
}

#[derive(Debug)]
pub struct Program {
    pub stmts: Vec<Expr>,
    /// Every name in the script and the builtins, indexed by `Name::id`.
    pub names: Rc<[Name]>,
    /// The slots of the top-level blocks; top-level names themselves are globals.
    pub frame: FrameInfo,
    /// Diagnostics that do not stop the script, in source order.
    pub warnings: Vec<Diag>,
}
