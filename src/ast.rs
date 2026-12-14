//! Syntax tree. Method calls and `a.{...}` are desugared to plain calls by the parser.

use std::{fmt, rc::Rc};

use crate::diag::Span;

/// Interned by the parser so equal names share one allocation.
pub type Name = Rc<str>;

#[derive(Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug)]
pub struct Block {
    pub stmts: Vec<Expr>,
    pub span: Span,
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

#[derive(Debug)]
pub enum Pattern {
    Name(Name, Span),
    Wild(Span),
    List(Vec<Pattern>, Span),
}

impl Pattern {
    pub fn span(&self) -> Span {
        match self {
            Pattern::Name(_, s) | Pattern::Wild(s) | Pattern::List(_, s) => *s,
        }
    }
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Pattern::Name(n, _) => write!(f, "{n}"),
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

#[derive(Debug)]
pub enum Target {
    Pattern(Pattern),
    /// `name[i][j] = v`
    Index {
        name: Name,
        name_span: Span,
        indices: Vec<Expr>,
    },
}

#[derive(Debug)]
pub struct LambdaDef {
    pub params: Vec<Pattern>,
    pub body: Block,
    /// Set when the lambda is directly assigned to a name; used in traces and hints.
    pub name: Option<Name>,
    /// Every name the body mentions (nested lambdas included): the capture candidates.
    pub uses: Vec<Name>,
    pub span: Span,
}

#[derive(Debug)]
pub enum ExprKind {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Vec<StrPiece>),
    Name(Name),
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
    While {
        cond: Box<Expr>,
        body: Block,
    },
    For {
        pat: Pattern,
        iter: Box<Expr>,
        body: Block,
    },
    Break,
    Continue,
    Assign {
        target: Target,
        op: Option<BinOp>,
        value: Box<Expr>,
    },
}

impl Expr {
    /// Statements whose value is never printed at top level.
    pub fn is_silent_statement(&self) -> bool {
        matches!(
            self.kind,
            ExprKind::Assign { .. }
                | ExprKind::While { .. }
                | ExprKind::For { .. }
                | ExprKind::Break
                | ExprKind::Continue
        )
    }
}

#[derive(Debug)]
pub struct Program {
    pub stmts: Vec<Expr>,
}
