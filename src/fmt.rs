//! `fox fmt`: layout-only formatter. It recomputes indentation, collapses runs of spaces between
//! tokens and removes the spaces around a member-call `.`; it never adds or removes spaces around
//! other operators, moves line breaks, or touches strings and comment text (strings never span
//! lines), so golfed one-liners keep their shape.

use crate::{
    diag::Diag,
    lexer::{self, Tok, Token},
    parser,
};

const INDENT: &str = "    ";

pub fn format(src: &str) -> Result<String, Vec<Diag>> {
    let crlf = src.find('\n').is_some_and(|i| src[..i].ends_with('\r'));
    let src = src.replace("\r\n", "\n");
    let (toks, errs) = lexer::lex(&src);
    if !errs.is_empty() {
        return Err(errs);
    }
    parser::parse(&src, toks.clone())?;
    let toks: Vec<&Token> = toks
        .iter()
        .filter(|t| !matches!(t.kind, Tok::Newline | Tok::Eof))
        .collect();
    let out = layout(&src, &toks);
    Ok(if crlf { out.replace('\n', "\r\n") } else { out })
}

fn is_open(t: &Tok) -> bool {
    matches!(t, Tok::LParen | Tok::LBracket | Tok::LBrace)
}

fn is_close(t: &Tok) -> bool {
    matches!(t, Tok::RParen | Tok::RBracket | Tok::RBrace)
}

/// A line ending in one of these continues onto the next (the parser skips the newline).
fn continues(t: &Tok) -> bool {
    use Tok::*;
    matches!(
        t,
        Eq | PlusEq
            | MinusEq
            | StarEq
            | SlashEq
            | SlashSlashEq
            | PercentEq
            | StarStarEq
            | CaretEq
            | PipeEq
            | AmpEq
            | ShlEq
            | ShrEq
            | Plus
            | Minus
            | Star
            | Slash
            | SlashSlash
            | Percent
            | StarStar
            | Pipe
            | Amp
            | Caret
            | Shl
            | Shr
            | EqEq
            | NotEq
            | Lt
            | Le
            | Gt
            | Ge
            | And
            | Or
            | Not
            | In
            | Coalesce
            | Question
    )
}

/// A space between `a` and `b` is dropped: before a `.` that follows an operand (a member call,
/// `xs .len`) and after any `.` (`xs. len`, `map(. len)`). A number keeps its space
/// (`1 .str`): joined, the lexer could read the `.` as part of a float.
fn tight(a: &Tok, b: &Tok) -> bool {
    use Tok::*;
    let operand = matches!(
        a,
        Ident(_) | Str(_) | Param(_) | Input | True | False | Nil | RParen | RBracket | RBrace
    );
    (*b == Dot && operand) || (*a == Dot && matches!(b, Ident(_) | LBracket | LBrace))
}

/// Indentation rule: `stack` holds, for every open bracket, the indent of the line that opened it.
/// A line indents one level past the innermost opener's line (so `f({` puts the body one level in,
/// not two). A line starting with closers sits at the indent of the line that opened the
/// outermost of them. A continuation (`.`-led line, or a line after a trailing binary operator)
/// gets one extra level.
fn layout(src: &str, toks: &[&Token]) -> String {
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut at = 0;
    for l in src.split('\n') {
        lines.push((at, l));
        at += l.len() + 1;
    }
    let mut out: Vec<String> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut ti = 0;
    let mut continuing = false;
    let mut prev_last: Option<Tok> = None;
    // Comment-only lines wait for the indent of the next code line.
    let mut pending: Vec<usize> = Vec::new();
    let mut blank = false;
    for &(start, line) in &lines {
        let end = start + line.len();
        let first = ti;
        while ti < toks.len() && toks[ti].span.start <= end {
            ti += 1;
        }
        let row = &toks[first..ti];
        let mut text = String::new();
        let mut prev_end = start;
        if row.is_empty() {
            let t = line.trim();
            if t.is_empty() {
                if !blank && !out.is_empty() {
                    out.push(String::new());
                }
                blank = true;
            } else {
                pending.push(out.len());
                out.push(t.trim_end().to_string());
                blank = false;
            }
            continue;
        }
        blank = false;
        let closers = row.iter().take_while(|t| is_close(&t.kind)).count();
        let mut inner = 0;
        let (base, cont) = if closers > 0 {
            let mut top = 0;
            for k in 0..closers {
                top = stack.pop().unwrap_or(0);
                if k == 0 {
                    inner = top + 1;
                }
            }
            (top, false)
        } else {
            let b = stack.last().map_or(0, |&i| i + 1);
            // A leading `.` after a comma or opener is a lambda argument, not a chain.
            let dot = row.first().is_some_and(|t| t.kind == Tok::Dot)
                && !prev_last
                    .as_ref()
                    .is_none_or(|k| is_open(k) || matches!(k, Tok::Comma | Tok::Colon | Tok::Semi));
            (b, dot || continuing)
        };
        let level = base + usize::from(cont);
        // Comment lines before a closer keep the block's inner level, not the closer's.
        let comment_level = if closers > 0 { inner } else { level };
        for i in pending.drain(..) {
            let c = std::mem::take(&mut out[i]);
            out[i] = format!("{}{c}", INDENT.repeat(comment_level));
        }
        text.push_str(&INDENT.repeat(level));
        let depth_before = stack.len();
        for (k, t) in row.iter().enumerate() {
            if k > 0 && t.span.start > prev_end && !tight(&row[k - 1].kind, &t.kind) {
                text.push(' ');
            }
            let tend = t.span.end;
            text.push_str(&src[t.span.start..tend]);
            prev_end = tend;
            if is_open(&t.kind) {
                stack.push(level);
            } else if is_close(&t.kind) && k >= closers {
                stack.pop();
            }
        }
        // The whitespace before a trailing comment is kept (it may be alignment).
        let rest = src[prev_end..end].trim_end();
        if rest.trim_start().starts_with('#') {
            text.push_str(rest);
        }
        // A trailing `:` continues a ternary, but ends a lambda header (which opens a bracket).
        continuing = row.last().is_some_and(|t| {
            continues(&t.kind) || (t.kind == Tok::Colon && stack.len() <= depth_before)
        });
        prev_last = row.last().map(|t| t.kind.clone());
        out.push(text);
    }
    for i in pending {
        out[i] = format!(
            "{}{}",
            INDENT.repeat(stack.last().map_or(0, |&i| i + 1)),
            out[i]
        );
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    if out.is_empty() {
        return String::new();
    }
    out.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::format;

    fn ok(src: &str) -> String {
        format(src).unwrap_or_else(|e| panic!("{src:?} rejected: {} errors", e.len()))
    }

    #[test]
    fn layout_table() {
        let cases: &[(&str, &str, &str)] = &[
            (
                "issue example",
                "prog_len =  .fold([0, 0], {[src, l], dst:\n        [dst, l + src.dist(dst)]\n    })[1]\n",
                "prog_len = .fold([0, 0], {[src, l], dst:\n    [dst, l + src.dist(dst)]\n})[1]\n",
            ),
            (
                "one level per line of openers",
                "f(g({\n1\n}))\n",
                "f(g({\n    1\n}))\n",
            ),
            (
                "closers start a line",
                "x = [\n1,\n[2,\n3\n]\n]\n",
                "x = [\n    1,\n    [2,\n        3\n    ]\n]\n",
            ),
            ("leading dot", "a\n.b\n  .c\n", "a\n    .b\n    .c\n"),
            (
                "trailing operator",
                "x = 1 +\n2 +\n3\ny = 1\n",
                "x = 1 +\n    2 +\n    3\ny = 1\n",
            ),
            (
                "brackets in strings",
                "x = \"a{b}(\"\ny = \"{ {1} }\"\n  z = 1\n",
                "x = \"a{b}(\"\ny = \"{ {1} }\"\nz = 1\n",
            ),
            (
                "comments",
                "if a {\n# one\nb\n  # two\n}\n# tail\n",
                "if a {\n    # one\n    b\n    # two\n}\n# tail\n",
            ),
            (
                "trailing comment alignment kept",
                "a = 1    # x\nb  =  2 # y   \n",
                "a = 1    # x\nb = 2 # y\n",
            ),
            ("tabs and spacing", "\tx\t=  [1,\t2]  \n", "x = [1, 2]\n"),
            (
                "dot spacing",
                "a = xs .flat. map(. fold(0, f)) .len\nb = f(x) .y + 1 .str\nc = [1, . [0]]\n",
                "a = xs.flat.map(.fold(0, f)).len\nb = f(x).y + 1 .str\nc = [1, .[0]]\n",
            ),
            (
                "golfed line untouched",
                "a=$$.lines.map(.nums.sum).max\n@a+1\n",
                "a=$$.lines.map(.nums.sum).max\n@a+1\n",
            ),
            (
                "blank lines",
                "\n\na = 1\n\n\n\nb = 2\n\n\n",
                "a = 1\n\nb = 2\n",
            ),
        ];
        for (name, input, want) in cases {
            assert_eq!(ok(input), *want, "{name}");
            assert_eq!(ok(want), *want, "{name} (idempotent)");
        }
    }

    #[test]
    fn crlf_preserved() {
        assert_eq!(ok("a =  1\r\n\r\n\r\nb = 2\r\n"), "a = 1\r\n\r\nb = 2\r\n");
    }

    #[test]
    fn unparseable_rejected() {
        assert!(format("a = (\n").is_err());
        assert!(format("a = \"x\n").is_err());
    }

    /// Every golden case and tour snippet that parses is already formatted.
    #[test]
    fn corpus_is_fixed_point() {
        let root = env!("CARGO_MANIFEST_DIR");
        let mut checked = 0;
        for dir in ["tests/cases", "site/tour", "site/recipes"] {
            for entry in std::fs::read_dir(format!("{root}/{dir}")).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().is_none_or(|e| e != "fox") {
                    continue;
                }
                let src = std::fs::read_to_string(&path).unwrap();
                if let Ok(out) = format(&src) {
                    assert_eq!(out, src, "{} is not formatted", path.display());
                    checked += 1;
                }
            }
        }
        assert!(checked > 20, "only {checked} files checked");
    }
}
