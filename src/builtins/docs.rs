//! Editor documentation generated from the registry: `fox builtins --json` feeds the VS Code
//! extension, and the same data renders the builtin list in `docs/spec.md`. Both generated files
//! are checked by tests; `just docs` rewrites them.

use std::fmt::Write as _;

use super::{AREAS, Builtin};

/// Hover text for keywords, operators and sigils (the tokens that are not builtin names).
pub struct Note {
    pub token: &'static str,
    pub doc: &'static str,
}

pub const NOTES: &[Note] = &[
    Note {
        token: "if",
        doc: "`if c {...} else if c {...} else {...}`: also an expression; a missing branch yields `nil`.",
    },
    Note {
        token: "else",
        doc: "`else {...}` or `else if c {...}`: the branch taken when the `if` condition is false.",
    },
    Note {
        token: "while",
        doc: "`while c {...}`: repeats the block while `c` is true.",
    },
    Note {
        token: "for",
        doc: "`for p in xs {...}`: `p` is a pattern (`x`, `_` or `[a, b]`), local to the loop. A dict yields keys; use `d.items` for `[k, v]` pairs.",
    },
    Note {
        token: "in",
        doc: "`for p in xs`, or the test `x in c`: element of a list, set or range; key of a dict; substring of a str. `not in` negates it.",
    },
    Note {
        token: "break",
        doc: "`break`: leaves the innermost loop.",
    },
    Note {
        token: "continue",
        doc: "`continue`: skips to the next iteration of the innermost loop.",
    },
    Note {
        token: "and",
        doc: "`a and b`: short-circuits and returns the deciding operand (`x and y` is `x` when `x` is false).",
    },
    Note {
        token: "or",
        doc: "`a or b`: short-circuits and returns the deciding operand (`x or 0` is a default).",
    },
    Note {
        token: "not",
        doc: "`not x`: boolean negation by truthiness. `nil`, `false`, `0`, `\"\"`, `[]`, `[:]`, `@[]` and empty ranges are false; a function has no truth value (error).",
    },
    Note {
        token: "true",
        doc: "The boolean `true`.",
    },
    Note {
        token: "false",
        doc: "The boolean `false`.",
    },
    Note {
        token: "nil",
        doc: "The absence of a value; false in conditions. `a ?? b` replaces it.",
    },
    Note {
        token: "??",
        doc: "`a ?? b`: `a` unless it is `nil`, then `b`. Short-circuits, right-associative.",
    },
    Note {
        token: "?",
        doc: "`c ? a : b`: conditional expression; only the chosen branch is evaluated. Lowest precedence, right-associative.",
    },
    Note {
        token: "..",
        doc: "`a..b`: lazy range from `a` up to but excluding `b`; `a..` is unbounded. Empty if `b < a`; use `.rev` to count down.",
    },
    Note {
        token: "..=",
        doc: "`a..=b`: lazy range including `b`.",
    },
    Note {
        token: "//",
        doc: "`a // b`: float division (`7 // 2 == 3.5`); `/` floors integers.",
    },
    Note {
        token: "/",
        doc: "`a / b`: division; on two integers it floors (`7/2 == 3`, `-7/2 == -4`). Use `//` for a float result.",
    },
    Note {
        token: "%",
        doc: "`a % b`: remainder with the sign of the divisor (`-1 % 5 == 4`), which suits grid wrap-around.",
    },
    Note {
        token: "**",
        doc: "`a ** b`: power, right-associative. Exact on integers (a negative exponent is an error); a float operand gives a float.",
    },
    Note {
        token: "|",
        doc: "`a | b`: bitwise or on nums; concatenation for lists and strs; union for sets; merge (right wins) for dicts.",
    },
    Note {
        token: "&",
        doc: "`a & b`: bitwise and on nums; intersection for sets; keys in both (left values) for dicts.",
    },
    Note {
        token: "^",
        doc: "`a ^ b`: bitwise xor on nums; symmetric difference for sets.",
    },
    Note {
        token: "$",
        doc: "`$`: the first implicit lambda parameter (same as `$1`), so `{$*2}` doubles. The arity is the highest `$n` used.",
    },
    Note {
        token: "$1",
        doc: "`$1`, `$2`, ...: implicit lambda parameters by position; the lambda's arity is the highest one used (`{$1+$2}`).",
    },
    Note {
        token: "$$",
        doc: "`$$`: the script's input as a single str.",
    },
    Note {
        token: "@[",
        doc: "`@[1, 2]`: set literal; `@[]` is the empty set.",
    },
    Note {
        token: "[:",
        doc: "`[a: 1]`: dict literal; `[:]` is the empty dict and `[:v]` an empty dict whose missing keys read as `v`.",
    },
    Note {
        token: ".",
        doc: "Member call: `a.f(b)` is `f(a, b)` and `a.f` is `f(a)`. A leading dot starts a lambda: `.nums.sum` is `{$.nums.sum}`, `.*2` is `{$*2}`, `.+` is `{$1+$2}`.",
    },
];

/// The registry doc plus the lifting note, so every consumer renders it the same way.
fn full_doc(b: &Builtin) -> String {
    if b.lift {
        format!("{} Maps over lists.", b.doc)
    } else {
        b.doc.to_string()
    }
}

/// Only quotes, backslashes and control characters need escaping; other text is kept as UTF-8.
fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The `{builtins, notes}` document, one entry per line so diffs of the checked-in copy read well.
pub fn json() -> String {
    let builtins: Vec<String> = AREAS
        .iter()
        .flat_map(|(area, bs)| bs.iter().map(move |b| (area, b)))
        .map(|(area, b)| {
            format!(
                "    {{\"name\": {}, \"area\": {}, \"lifts\": {}, \"sig\": {}, \"doc\": {}, \"example\": {}}}",
                json_str(b.name),
                json_str(area),
                b.lift,
                json_str(b.sig),
                json_str(&full_doc(b)),
                json_str(b.example)
            )
        })
        .collect();
    let notes: Vec<String> = NOTES
        .iter()
        .map(|n| {
            format!(
                "    {{\"token\": {}, \"doc\": {}}}",
                json_str(n.token),
                json_str(n.doc)
            )
        })
        .collect();
    format!(
        "{{\n  \"builtins\": [\n{}\n  ],\n  \"notes\": [\n{}\n  ]\n}}\n",
        builtins.join(",\n"),
        notes.join(",\n")
    )
}

#[cfg(test)]
const BEGIN: &str = "<!-- builtins:begin -->";
#[cfg(test)]
const END: &str = "<!-- builtins:end -->";

/// The generated region of `docs/spec.md`, markers included.
#[cfg(test)]
fn markdown() -> String {
    let mut out = format!(
        "{BEGIN}\n<!-- Generated from the registry in `src/builtins`; edit the docs there and run `just docs`. -->\n"
    );
    for (area, builtins) in super::AREAS {
        let _ = write!(out, "\n### {area}\n\n");
        for b in *builtins {
            let _ = writeln!(out, "- `{}`: {}", b.sig, full_doc(b));
            let _ = writeln!(out, "  Example: `{}`", b.example);
        }
    }
    out.push('\n');
    out.push_str(END);
    out
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, io::Write, path::PathBuf, rc::Rc};

    use super::{super::all, *};
    use crate::{eval::Interp, lexer, parser};

    fn root(rel: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)
    }

    /// Reads a checked-in file with line endings normalized, since a Windows checkout may use CRLF.
    fn read_lf(rel: &str) -> String {
        std::fs::read_to_string(root(rel))
            .unwrap_or_else(|e| panic!("cannot read {rel}: {e}"))
            .replace("\r\n", "\n")
    }

    /// `just docs` sets `FOX_BLESS` to rewrite the generated files instead of failing.
    fn check_generated(rel: &str, want: &str) {
        if std::env::var_os("FOX_BLESS").is_some() {
            std::fs::write(root(rel), want).expect("write generated file");
        }
        assert_eq!(
            read_lf(rel),
            want,
            "{rel} is stale: run `just docs` to regenerate it"
        );
    }

    #[test]
    fn registry_entries_are_consistent() {
        for b in all() {
            let params: Vec<&str> = b.params.split(", ").collect();
            assert_eq!(params.len(), b.arity, "`{}`: params vs arity", b.name);
            let sig_params = check_sig(b.sig).unwrap_or_else(|e| panic!("`{}`: sig: {e}", b.name));
            assert_eq!(sig_params, params, "`{}`: sig params vs params", b.name);
            assert!(
                b.sig.starts_with(&format!("{}(", b.name)),
                "`{}`: sig must start with the name",
                b.name
            );
            assert!(
                !b.lift || b.arity > 0,
                "`{}`: lift needs a parameter",
                b.name
            );
            assert!(
                !b.doc.is_empty() && !b.doc.contains('\n'),
                "`{}`: doc",
                b.name
            );
        }
    }

    const TYPES: &[&str] = &[
        "num", "str", "bool", "nil", "list", "dict", "set", "range", "fn", "any", "iter",
    ];

    /// Checks `name(p: type, ...) → type` against the vocabulary and returns the parameter names.
    /// Types: `T | T`, `name[T, ...]`, a pair `[T, T]`, or a function shape `x → T` /
    /// `(a, b) → T` whose parameter names are free-form (they only label the callback's
    /// arguments). Everything else in a type position must be a vocabulary word.
    fn check_sig(sig: &str) -> Result<Vec<&str>, String> {
        let mut p = SigParser { rest: sig };
        p.ident()?;
        p.eat("(")?;
        let mut names = Vec::new();
        if !p.peek(")") {
            loop {
                names.push(p.ident()?);
                p.eat(":")?;
                p.ty()?;
                if p.peek(")") {
                    break;
                }
                p.eat(",")?;
            }
        }
        p.eat(")")?;
        p.eat("→")?;
        p.ty()?;
        match p.rest.trim() {
            "" => Ok(names),
            r => Err(format!("trailing `{r}`")),
        }
    }

    struct SigParser<'a> {
        rest: &'a str,
    }

    impl<'a> SigParser<'a> {
        fn peek(&mut self, tok: &str) -> bool {
            self.rest = self.rest.trim_start();
            self.rest.starts_with(tok)
        }

        fn eat(&mut self, tok: &str) -> Result<(), String> {
            if self.peek(tok) {
                self.rest = &self.rest[tok.len()..];
                Ok(())
            } else {
                Err(format!("expected `{tok}` at `{}`", self.rest))
            }
        }

        fn ident(&mut self) -> Result<&'a str, String> {
            self.rest = self.rest.trim_start();
            let end = self
                .rest
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .unwrap_or(self.rest.len());
            if end == 0 {
                return Err(format!("expected a name at `{}`", self.rest));
            }
            let (id, rest) = self.rest.split_at(end);
            self.rest = rest;
            Ok(id)
        }

        fn ty(&mut self) -> Result<(), String> {
            // A function shape starts with `(names) →` or `name →`.
            if self.peek("(") {
                self.eat("(")?;
                while !self.peek(")") {
                    self.ident()?;
                    if !self.peek(")") {
                        self.eat(",")?;
                    }
                }
                self.eat(")")?;
                self.eat("→")?;
                return self.ty();
            }
            let save = self.rest;
            if !self.peek("[") && self.ident().is_ok() && self.peek("→") {
                self.eat("→")?;
                return self.ty();
            }
            self.rest = save;
            loop {
                self.atom()?;
                if !self.peek("|") {
                    return Ok(());
                }
                self.eat("|")?;
            }
        }

        fn atom(&mut self) -> Result<(), String> {
            if self.peek("[") {
                self.eat("[")?;
                self.args()?;
                return self.eat("]");
            }
            let id = self.ident()?;
            if !TYPES.contains(&id) {
                return Err(format!("`{id}` is not in the type vocabulary"));
            }
            if self.peek("[") {
                self.eat("[")?;
                self.args()?;
                self.eat("]")?;
            }
            Ok(())
        }

        fn args(&mut self) -> Result<(), String> {
            loop {
                self.ty()?;
                if !self.peek(",") {
                    return Ok(());
                }
                self.eat(",")?;
            }
        }
    }

    #[test]
    fn sig_checker_accepts_and_rejects() {
        assert!(check_sig("f(x: iter[[any, num]], g: (a, b) → bool | nil) → list[str]").is_ok());
        assert!(check_sig("f(x: lst) → num").is_err());
        assert!(check_sig("f(x: num) → string").is_err());
        assert!(check_sig("f(x: num)").is_err());
        assert!(check_sig("f(x) → num").is_err());
    }

    struct Capture(Rc<RefCell<Vec<u8>>>);

    impl Write for Capture {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Runs `code` and returns the literal form of its last expression. A `;` splits setup
    /// statements from that expression.
    fn eval(code: &str) -> Result<String, String> {
        let (setup, last) = code.rsplit_once(';').unwrap_or(("", code));
        let src = format!("{setup}\n[{last}].print\n");
        let (toks, lex_errs) = lexer::lex(&src);
        if let Some(e) = lex_errs.first() {
            return Err(e.render("example", &src));
        }
        let prog = parser::parse(&src, toks).map_err(|e| e[0].render("example", &src))?;
        let buf = Rc::new(RefCell::new(Vec::new()));
        let mut interp = Interp::new(String::new(), Box::new(Capture(buf.clone())));
        interp.set_source(&src);
        interp.run(&prog).map_err(|e| e.render("example", &src))?;
        interp.flush();
        let out = String::from_utf8(buf.borrow().clone()).expect("utf-8 output");
        // Output of the example itself (`print`) precedes the wrapped result line.
        let line = out.lines().last().unwrap_or_default();
        Ok(line[1..line.len() - 1].to_string())
    }

    #[test]
    fn examples_produce_their_stated_result() {
        for b in all() {
            let (code, want) = b
                .example
                .split_once("  # ")
                .unwrap_or_else(|| panic!("`{}`: example needs `  # result`", b.name));
            match eval(code) {
                Ok(got) => assert_eq!(got, want, "`{}`: example `{code}`", b.name),
                Err(e) => panic!("`{}`: example `{code}` failed:\n{e}", b.name),
            }
        }
    }

    #[test]
    fn extension_docs_are_current() {
        check_generated("editors/vscode/fox-docs.json", &json());
    }

    #[test]
    fn spec_builtins_section_is_current() {
        let spec = read_lf("docs/spec.md");
        let (b, e) = (
            spec.find(BEGIN).expect("begin marker in spec"),
            spec.find(END).expect("end marker in spec"),
        );
        let want = format!("{}{}{}", &spec[..b], markdown(), &spec[e + END.len()..]);
        check_generated("docs/spec.md", &want);
    }
}
