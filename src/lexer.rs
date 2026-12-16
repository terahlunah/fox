//! Lexer: source text to tokens with byte spans.
//!
//! Newlines are emitted as tokens (collapsed); the parser decides where they are insignificant.
//! Interpolated strings carry the tokens of each `{expr}` so the parser needs no re-lexing.

use num_bigint::BigInt;

use crate::diag::{Diag, Span};

#[derive(Clone, Debug, PartialEq)]
pub enum StrPart {
    Lit(String),
    /// Tokens of the interpolated expression, terminated by `Tok::Eof`.
    Interp(Vec<Token>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Int(i64),
    /// An integer literal beyond i64.
    Big(BigInt),
    Float(f64),
    Str(Vec<StrPart>),
    Ident(String),
    /// `$` (= `$1`), `$2`, ...
    Param(u32),
    /// `$$`
    Input,
    If,
    Else,
    Match,
    While,
    For,
    In,
    Break,
    Continue,
    Ret,
    And,
    Or,
    Not,
    True,
    False,
    Nil,
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    /// `@`: marks a print statement
    At,
    /// `@@`: marks a dbg statement
    AtAt,
    Comma,
    Colon,
    Semi,
    Dot,
    DotDot,
    DotDotEq,
    Question,
    /// `??`
    Coalesce,
    Eq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    SlashSlashEq,
    PercentEq,
    StarStarEq,
    CaretEq,
    PipeEq,
    AmpEq,
    ShlEq,
    ShrEq,
    Plus,
    Minus,
    Star,
    Slash,
    SlashSlash,
    Percent,
    StarStar,
    Pipe,
    Amp,
    Caret,
    Shl,
    Shr,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Newline,
    Eof,
}

impl Tok {
    /// Wording for "expected X, found Y" messages.
    pub fn describe(&self) -> String {
        let sym = |s: &str| format!("'{s}'");
        match self {
            Tok::Int(n) => format!("number {n}"),
            Tok::Big(n) => format!("number {n}"),
            Tok::Float(n) => format!("number {n}"),
            Tok::Str(_) => "string".into(),
            Tok::Ident(s) => format!("name '{s}'"),
            Tok::Param(1) => sym("$"),
            Tok::Param(n) => sym(&format!("${n}")),
            Tok::Input => sym("$$"),
            Tok::If => sym("if"),
            Tok::Else => sym("else"),
            Tok::Match => sym("match"),
            Tok::While => sym("while"),
            Tok::For => sym("for"),
            Tok::In => sym("in"),
            Tok::Break => sym("break"),
            Tok::Continue => sym("continue"),
            Tok::Ret => sym("ret"),
            Tok::And => sym("and"),
            Tok::Or => sym("or"),
            Tok::Not => sym("not"),
            Tok::True => sym("true"),
            Tok::False => sym("false"),
            Tok::Nil => sym("nil"),
            Tok::LParen => sym("("),
            Tok::RParen => sym(")"),
            Tok::LBracket => sym("["),
            Tok::RBracket => sym("]"),
            Tok::LBrace => sym("{"),
            Tok::RBrace => sym("}"),
            Tok::At => sym("@"),
            Tok::AtAt => sym("@@"),
            Tok::Comma => sym(","),
            Tok::Colon => sym(":"),
            Tok::Semi => sym(";"),
            Tok::Dot => sym("."),
            Tok::DotDot => sym(".."),
            Tok::DotDotEq => sym("..="),
            Tok::Question => sym("?"),
            Tok::Coalesce => sym("??"),
            Tok::Eq => sym("="),
            Tok::PlusEq => sym("+="),
            Tok::MinusEq => sym("-="),
            Tok::StarEq => sym("*="),
            Tok::SlashEq => sym("/="),
            Tok::SlashSlashEq => sym("//="),
            Tok::PercentEq => sym("%="),
            Tok::StarStarEq => sym("**="),
            Tok::CaretEq => sym("^="),
            Tok::PipeEq => sym("|="),
            Tok::AmpEq => sym("&="),
            Tok::ShlEq => sym("<<="),
            Tok::ShrEq => sym(">>="),
            Tok::Plus => sym("+"),
            Tok::Minus => sym("-"),
            Tok::Star => sym("*"),
            Tok::Slash => sym("/"),
            Tok::SlashSlash => sym("//"),
            Tok::Percent => sym("%"),
            Tok::StarStar => sym("**"),
            Tok::Pipe => sym("|"),
            Tok::Amp => sym("&"),
            Tok::Caret => sym("^"),
            Tok::Shl => sym("<<"),
            Tok::Shr => sym(">>"),
            Tok::EqEq => sym("=="),
            Tok::NotEq => sym("!="),
            Tok::Lt => sym("<"),
            Tok::Le => sym("<="),
            Tok::Gt => sym(">"),
            Tok::Ge => sym(">="),
            Tok::Newline => "newline".into(),
            Tok::Eof => "end of file".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: Tok,
    pub span: Span,
}

pub fn lex(src: &str) -> (Vec<Token>, Vec<Diag>) {
    let mut lx = Lexer {
        src,
        pos: 0,
        closed: false,
        errors: Vec::new(),
    };
    let toks = lx.tokens(false);
    (toks, lx.errors)
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    /// Set when a nested `tokens` call stopped at its closing `}` rather than at end of input.
    closed: bool,
    errors: Vec<Diag>,
}

fn keyword(s: &str) -> Option<Tok> {
    Some(match s {
        "if" => Tok::If,
        "else" => Tok::Else,
        "match" => Tok::Match,
        "while" => Tok::While,
        "for" => Tok::For,
        "in" => Tok::In,
        "break" => Tok::Break,
        "continue" => Tok::Continue,
        "ret" => Tok::Ret,
        "and" => Tok::And,
        "or" => Tok::Or,
        "not" => Tok::Not,
        "true" => Tok::True,
        "false" => Tok::False,
        "nil" => Tok::Nil,
        _ => return None,
    })
}

impl Lexer<'_> {
    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.src[self.pos..].chars().nth(n)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.pos += c.len_utf8();
            true
        } else {
            false
        }
    }

    fn err(&mut self, msg: impl Into<String>, span: Span) {
        self.errors.push(Diag::new(msg, span));
    }

    /// Adds a hint to the most recent error.
    fn hint(&mut self, hint: impl Into<String>) {
        if let Some(d) = self.errors.pop() {
            self.errors.push(d.hint(hint));
        }
    }

    /// Lexes until end of input, or (nested) until the `}` closing a string interpolation.
    fn tokens(&mut self, nested: bool) -> Vec<Token> {
        let mut out: Vec<Token> = Vec::new();
        let mut depth = 0usize;
        loop {
            // Whitespace and comments.
            while let Some(c) = self.peek() {
                if c == '#' {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.bump();
                    }
                } else if c == '\n' {
                    if nested {
                        // An interpolation cannot span lines.
                        self.closed = false;
                        out.push(Token {
                            kind: Tok::Eof,
                            span: Span::new(self.pos, self.pos),
                        });
                        return out;
                    }
                    if !nested && out.last().is_some_and(|t| t.kind != Tok::Newline) {
                        out.push(Token {
                            kind: Tok::Newline,
                            span: Span::new(self.pos, self.pos + 1),
                        });
                    }
                    self.bump();
                } else if c.is_whitespace() {
                    self.bump();
                } else {
                    break;
                }
            }
            let start = self.pos;
            let Some(c) = self.bump() else {
                self.closed = false;
                // Errors "at the end of file" point just past the last real token.
                let end = out
                    .iter()
                    .rev()
                    .find(|t| t.kind != Tok::Newline)
                    .map_or(start, |t| t.span.end);
                out.push(Token {
                    kind: Tok::Eof,
                    span: Span::new(end, end),
                });
                return out;
            };
            let kind = match c {
                '"' => self.string(start),
                '0'..='9' => {
                    self.pos = start;
                    self.number()
                }
                c if c.is_ascii_alphabetic() || c == '_' => {
                    while self
                        .peek()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        self.bump();
                    }
                    let word = &self.src[start..self.pos];
                    keyword(word).unwrap_or_else(|| Tok::Ident(word.to_string()))
                }
                '$' => {
                    if self.eat('$') {
                        Tok::Input
                    } else {
                        let ds = self.pos;
                        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                            self.bump();
                        }
                        if ds == self.pos {
                            Tok::Param(1)
                        } else {
                            match self.src[ds..self.pos].parse::<u32>() {
                                Ok(0) => {
                                    self.err(
                                        "parameters are numbered from `$1`",
                                        Span::new(start, self.pos),
                                    );
                                    continue;
                                }
                                Ok(n) => Tok::Param(n),
                                Err(_) => {
                                    self.err(
                                        "parameter number too large",
                                        Span::new(start, self.pos),
                                    );
                                    continue;
                                }
                            }
                        }
                    }
                }
                '(' => Tok::LParen,
                ')' => Tok::RParen,
                '[' => Tok::LBracket,
                ']' => Tok::RBracket,
                '{' => {
                    depth += 1;
                    Tok::LBrace
                }
                '}' => {
                    if nested && depth == 0 {
                        self.closed = true;
                        out.push(Token {
                            kind: Tok::Eof,
                            span: Span::new(start, start),
                        });
                        return out;
                    }
                    depth = depth.saturating_sub(1);
                    Tok::RBrace
                }
                '@' if self.eat('@') => Tok::AtAt,
                '@' => Tok::At,
                ',' => Tok::Comma,
                ':' => Tok::Colon,
                ';' => Tok::Semi,
                '.' => {
                    if self.eat('.') {
                        if self.eat('=') {
                            Tok::DotDotEq
                        } else {
                            Tok::DotDot
                        }
                    } else if self.peek().is_some_and(|c| c.is_ascii_digit()) {
                        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                            self.bump();
                        }
                        let lit = self.src[start..self.pos].to_string();
                        self.err(
                            format!("`{lit}` is not a valid number"),
                            Span::new(start, self.pos),
                        );
                        self.hint(format!(
                            "a float needs a leading digit: `0{lit}`; a leading `.` starts a lambda"
                        ));
                        continue;
                    } else {
                        Tok::Dot
                    }
                }
                '?' => {
                    if self.eat('?') {
                        Tok::Coalesce
                    } else {
                        Tok::Question
                    }
                }
                '=' => {
                    if self.eat('=') {
                        Tok::EqEq
                    } else {
                        Tok::Eq
                    }
                }
                '!' => {
                    if self.eat('=') {
                        Tok::NotEq
                    } else {
                        self.err("unexpected character `!`", Span::new(start, self.pos));
                        self.hint("use `not` for negation and `!=` for inequality");
                        continue;
                    }
                }
                '<' => {
                    if self.eat('<') {
                        if self.eat('=') { Tok::ShlEq } else { Tok::Shl }
                    } else if self.eat('=') {
                        Tok::Le
                    } else {
                        Tok::Lt
                    }
                }
                '>' => {
                    if self.eat('>') {
                        if self.eat('=') { Tok::ShrEq } else { Tok::Shr }
                    } else if self.eat('=') {
                        Tok::Ge
                    } else {
                        Tok::Gt
                    }
                }
                '+' => {
                    if self.eat('=') {
                        Tok::PlusEq
                    } else {
                        Tok::Plus
                    }
                }
                '-' => {
                    if self.eat('=') {
                        Tok::MinusEq
                    } else {
                        Tok::Minus
                    }
                }
                '*' => {
                    if self.eat('*') {
                        if self.eat('=') {
                            Tok::StarStarEq
                        } else {
                            Tok::StarStar
                        }
                    } else if self.eat('=') {
                        Tok::StarEq
                    } else {
                        Tok::Star
                    }
                }
                '/' => {
                    if self.eat('/') {
                        if self.eat('=') {
                            Tok::SlashSlashEq
                        } else {
                            Tok::SlashSlash
                        }
                    } else if self.eat('=') {
                        Tok::SlashEq
                    } else {
                        Tok::Slash
                    }
                }
                '%' => {
                    if self.eat('=') {
                        Tok::PercentEq
                    } else {
                        Tok::Percent
                    }
                }
                '|' => {
                    if self.eat('=') {
                        Tok::PipeEq
                    } else {
                        Tok::Pipe
                    }
                }
                '&' => {
                    if self.eat('=') {
                        Tok::AmpEq
                    } else {
                        Tok::Amp
                    }
                }
                '^' => {
                    if self.eat('=') {
                        Tok::CaretEq
                    } else {
                        Tok::Caret
                    }
                }
                c => {
                    self.err(
                        format!("unexpected character `{c}`"),
                        Span::new(start, self.pos),
                    );
                    continue;
                }
            };
            out.push(Token {
                kind,
                span: Span::new(start, self.pos),
            });
        }
    }

    fn number(&mut self) -> Tok {
        let start = self.pos;
        let radix = match (self.peek(), self.peek_at(1)) {
            (Some('0'), Some('x')) => Some(16),
            (Some('0'), Some('b')) => Some(2),
            _ => None,
        };
        if let Some(radix) = radix {
            self.pos += 2;
            let ds = self.pos;
            while self.peek().is_some_and(|c| c.is_digit(radix)) {
                self.bump();
            }
            let span = Span::new(start, self.pos);
            if ds == self.pos {
                self.err("missing digits after the radix prefix", span);
                return Tok::Int(0);
            }
            return self.integer(ds, radix);
        }
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.bump();
        }
        // A fraction needs a digit after the dot: `1..5` and `5.str` are not floats.
        if self.peek() == Some('.') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
            self.bump();
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.bump();
            }
            return Tok::Float(self.src[start..self.pos].parse().unwrap_or(0.0));
        }
        self.integer(start, 10)
    }

    /// The digits `src[from..pos]`, as `Int` when they fit and `Big` otherwise.
    fn integer(&mut self, from: usize, radix: u32) -> Tok {
        let digits = &self.src[from..self.pos];
        match i64::from_str_radix(digits, radix) {
            Ok(n) => Tok::Int(n),
            Err(_) => Tok::Big(
                BigInt::parse_bytes(digits.as_bytes(), radix).expect("lexer checked the digits"),
            ),
        }
    }

    fn string(&mut self, open: usize) -> Tok {
        let mut parts = Vec::new();
        let mut lit = String::new();
        loop {
            let at = self.pos;
            // Strings end at the line: a missing quote must not swallow the rest of the file.
            if self.peek() == Some('\n') {
                self.err("unterminated string", Span::new(open, open + 1));
                self.hint("add a closing `\"` on the same line; write a line break as `\\n`");
                break;
            }
            match self.bump() {
                None => {
                    self.err("unterminated string", Span::new(open, open + 1));
                    self.hint("add a closing `\"`");
                    break;
                }
                Some('"') => break,
                Some('\\') => match self.bump() {
                    Some('n') => lit.push('\n'),
                    Some('t') => lit.push('\t'),
                    Some('r') => lit.push('\r'),
                    Some('\\') => lit.push('\\'),
                    Some('"') => lit.push('"'),
                    Some('{') => lit.push('{'),
                    other => {
                        let end = self.pos;
                        let shown = other.map(|c| c.to_string()).unwrap_or_default();
                        self.err(format!("unknown escape `\\{shown}`"), Span::new(at, end));
                        self.hint("escapes are `\\n \\r \\t \\\\ \\\" \\{`");
                    }
                },
                Some('{') => {
                    if !lit.is_empty() {
                        parts.push(StrPart::Lit(std::mem::take(&mut lit)));
                    }
                    let before = self.pos;
                    self.closed = false;
                    let toks = self.tokens(true);
                    if !self.closed {
                        self.err("unterminated interpolation", Span::new(at, before));
                        self.hint("add a closing `}`");
                    } else if toks.len() == 1 {
                        self.err("empty interpolation", Span::new(at, self.pos));
                        self.hint("write a literal brace as `\\{`");
                    }
                    parts.push(StrPart::Interp(toks));
                    if !self.closed {
                        break;
                    }
                }
                Some(c) => lit.push(c),
            }
        }
        if !lit.is_empty() || parts.is_empty() {
            parts.push(StrPart::Lit(lit));
        }
        Tok::Str(parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<Tok> {
        let (toks, errs) = lex(src);
        assert!(errs.is_empty(), "{errs:?}");
        toks.into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn numbers() {
        assert_eq!(
            kinds("42 0x1f 0b101 1.5"),
            [
                Tok::Int(42),
                Tok::Int(31),
                Tok::Int(5),
                Tok::Float(1.5),
                Tok::Eof
            ]
        );
    }

    #[test]
    fn dots_after_numbers_are_not_fractions() {
        assert_eq!(
            kinds("1..5 2..=3 4.str"),
            [
                Tok::Int(1),
                Tok::DotDot,
                Tok::Int(5),
                Tok::Int(2),
                Tok::DotDotEq,
                Tok::Int(3),
                Tok::Int(4),
                Tok::Dot,
                Tok::Ident("str".into()),
                Tok::Eof
            ]
        );
    }

    #[test]
    fn leading_dot_float_is_an_error() {
        let (_, errs) = lex(".5");
        assert_eq!(errs.len(), 1);
        assert!(errs[0].hints[0].contains("0.5"));
    }

    #[test]
    fn dollars() {
        assert_eq!(
            kinds("$$ $ $1 $12"),
            [
                Tok::Input,
                Tok::Param(1),
                Tok::Param(1),
                Tok::Param(12),
                Tok::Eof
            ]
        );
    }

    #[test]
    fn operators_are_greedy() {
        assert_eq!(
            kinds("** // ?? ..= != <= >= |= << >> <<= >>= //= %= **= ^="),
            [
                Tok::StarStar,
                Tok::SlashSlash,
                Tok::Coalesce,
                Tok::DotDotEq,
                Tok::NotEq,
                Tok::Le,
                Tok::Ge,
                Tok::PipeEq,
                Tok::Shl,
                Tok::Shr,
                Tok::ShlEq,
                Tok::ShrEq,
                Tok::SlashSlashEq,
                Tok::PercentEq,
                Tok::StarStarEq,
                Tok::CaretEq,
                Tok::Eof
            ]
        );
    }

    #[test]
    fn newlines_collapse_and_comments_are_skipped() {
        assert_eq!(
            kinds("a # c\n\n\n b"),
            [
                Tok::Ident("a".into()),
                Tok::Newline,
                Tok::Ident("b".into()),
                Tok::Eof
            ]
        );
    }

    #[test]
    fn string_escapes_and_interpolation() {
        let k = kinds(r#""a\n\{{x+1}b""#);
        let Tok::Str(parts) = &k[0] else { panic!() };
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0], StrPart::Lit("a\n{".into()));
        let StrPart::Interp(t) = &parts[1] else {
            panic!()
        };
        assert_eq!(t.len(), 4);
        assert_eq!(parts[2], StrPart::Lit("b".into()));
    }

    #[test]
    fn nested_braces_and_strings_in_interpolation() {
        let k = kinds(r#""{ {x: x}(1) }{"}"}""#);
        let Tok::Str(parts) = &k[0] else { panic!() };
        assert_eq!(parts.len(), 2);
    }
}
