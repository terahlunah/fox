//! Editor documentation generated from the registry: `fox builtins --json` feeds the VS Code
//! extension, and the same data renders the builtin list in `docs/spec.md` and the static entry
//! list of `site/reference.html`, plus `site/llms.txt` and `site/llms-full.txt` for agents. The
//! generated files are checked by tests; `just docs` rewrites them.

use std::fmt::Write as _;

use super::{AREAS, Builtin};

/// Which reference group an entry belongs to.
#[derive(Clone, Copy)]
pub enum Kind {
    Keywords,
    Operators,
    Syntax,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Keywords => "Keywords",
            Kind::Operators => "Operators",
            Kind::Syntax => "Syntax",
        }
    }
}

/// A reference entry for a token that is not a builtin name: keyword, operator or syntax form.
/// `token` is shown and looked up by editors. An operator entry may list several space-separated
/// tokens that share one doc (`== !=`); the extension indexes each of them.
pub struct Note {
    pub kind: Kind,
    pub token: &'static str,
    pub doc: &'static str,
    /// `code  # result`, checked like a builtin example.
    pub example: &'static str,
}

const fn n(kind: Kind, token: &'static str, doc: &'static str, example: &'static str) -> Note {
    Note {
        kind,
        token,
        doc,
        example,
    }
}

use Kind::{Keywords as K, Operators as O, Syntax as S};

pub const NOTES: &[Note] = &[
    n(
        K,
        "if",
        "`if c {...} else if c {...} else {...}`: also an expression; a missing branch yields `nil`.",
        "x = 7; if x > 5 {\"big\"} else {\"small\"}  # \"big\"",
    ),
    n(
        K,
        "else",
        "`else {...}` or `else if c {...}`: the branch taken when the `if` condition is false.",
        "if 1 > 2 {\"a\"} else if 2 > 1 {\"b\"} else {\"c\"}  # \"b\"",
    ),
    n(
        K,
        "match",
        "`match e { p: s ... }`: runs the first arm whose pattern matches `e` (an error if none does; end with `_:`). An arm is one statement or a `{...}` block. Patterns add literals and repeated names (`[a, a]` matches equal values).",
        "match [\"add\", 2, 2] {[\"add\", a, a]: \"double\"}  # \"double\"",
    ),
    n(
        K,
        "while",
        "`while c {...}`: repeats the block while `c` is true.",
        "i = 0; while i < 3 {i += 1}; i  # 3",
    ),
    n(
        K,
        "for",
        "`for p in xs {...}`: `p` is a pattern (`x`, `_` or `[a, b]`), local to the loop. A dict yields `[k, v]` pairs.",
        "s = 0; for [a, b] in [[1, 2], [3, 4]] {s += a * b}; s  # 14",
    ),
    n(
        K,
        "in",
        "The loop `for p in xs`, or the test `x in c`: element of a list, set or range; key of a dict (not a pair); substring of a str. `not in` negates the test.",
        "\"b\" in \"abc\"  # true",
    ),
    n(
        K,
        "break",
        "`break`: leaves the innermost loop.",
        "s = 0; for x in 1..10 {if x > 3 {break}; s += x}; s  # 6",
    ),
    n(
        K,
        "continue",
        "`continue`: skips to the next iteration of the innermost loop.",
        "s = 0; for x in 1..6 {if x % 2 == 0 {continue}; s += x}; s  # 9",
    ),
    n(
        K,
        "ret",
        "`ret e`: exits the innermost lambda with `e` (nil when bare), even from inside a loop. Only valid inside a lambda; a builtin calling the lambda (`map`, `filter`, ...) just receives the value.",
        "f = {x: if x < 0 {ret 0}; x * 2}; [f(-1), f(4)]  # [0, 8]",
    ),
    n(
        K,
        "and",
        "`a and b`: short-circuits and returns the deciding operand (`x and y` is `x` when `x` is false).",
        "3 and 5  # 5",
    ),
    n(
        K,
        "or",
        "`a or b`: short-circuits and returns the deciding operand (`x or 0` is a default).",
        "0 or 7  # 7",
    ),
    n(
        K,
        "not",
        "`not x`: boolean negation by truthiness. `nil`, `false`, `0`, `\"\"`, `[]`, `[:]`, `&[]` and empty ranges are false; a function has no truth value (error).",
        "not []  # true",
    ),
    n(K, "true", "The boolean `true`.", "1 < 2  # true"),
    n(K, "false", "The boolean `false`.", "1 > 2  # false"),
    n(
        K,
        "nil",
        "The absence of a value; false in conditions. A missing `get` yields it, and `a ?? b` replaces it.",
        "[\"a\": 1].get(\"b\")  # nil",
    ),
    n(
        O,
        "+",
        "Addition. Element-wise on lists, where a number operand is broadcast. Strings and lists concatenate with `|`, not `+`.",
        "[1, 2] + [10, 20]  # [11, 22]",
    ),
    n(
        O,
        "-",
        "Subtraction. Element-wise on lists, where a number operand is broadcast; difference on sets.",
        "[5, 7] - 1  # [4, 6]",
    ),
    n(
        O,
        "*",
        "Multiplication. Element-wise on lists, where a number operand is broadcast; `s * n` repeats a str `n` times.",
        "\"ab\" * 3  # \"ababab\"",
    ),
    n(
        O,
        "/",
        "`a / b`: division; on two integers it floors (`7/2 == 3`, `-7/2 == -4`). Use `//` for a float result.",
        "-7 / 2  # -4",
    ),
    n(
        O,
        "//",
        "`a // b`: float division (`7 // 2 == 3.5`); `/` floors integers.",
        "7 // 2  # 3.5",
    ),
    n(
        O,
        "%",
        "`a % b`: remainder with the sign of the divisor (`-1 % 5 == 4`), which suits grid wrap-around.",
        "-1 % 5  # 4",
    ),
    n(
        O,
        "**",
        "`a ** b`: power, right-associative. Exact on integers (a negative exponent is an error); a float operand gives a float.",
        "2 ** 10  # 1024",
    ),
    n(
        O,
        "== !=",
        "Structural equality of any two values; dict and set order is ignored.",
        "[1, [2]] == [1, [2]]  # true",
    ),
    n(
        O,
        "< <= > >=",
        "Ordering: numbers by value, strings and lists lexicographically. Other mixed types are an error.",
        "[1, 2] < [1, 3]  # true",
    ),
    n(
        O,
        "|",
        "`a | b`: bitwise or on nums; concatenation for lists and strs; union for sets; merge (right wins) for dicts.",
        "[1, 2] | [3]  # [1, 2, 3]",
    ),
    n(
        O,
        "&",
        "`a & b`: bitwise and on nums; intersection for sets; keys in both (left values) for dicts.",
        "&[1, 2, 3] & &[2, 3, 4]  # &[2, 3]",
    ),
    n(
        O,
        "^",
        "`a ^ b`: bitwise xor on nums; symmetric difference for sets.",
        "5 ^ 3  # 6",
    ),
    n(
        O,
        "??",
        "`a ?? b`: `a` unless it is `nil`, then `b`. Short-circuits, right-associative.",
        "[\"a\": 1].get(\"b\") ?? 0  # 0",
    ),
    n(
        O,
        "?:",
        "`c ? a : b`: conditional expression; only the chosen branch is evaluated. Lowest precedence, right-associative.",
        "5 > 3 ? \"yes\" : \"no\"  # \"yes\"",
    ),
    n(
        O,
        "<< >>",
        "`a << b`, `a >> b`: shift integers left or right by `b` bits, any size; `>>` rounds toward negative infinity. A negative `b` is an error. Binds looser than `+` and tighter than `&`.",
        "1 << 70 >> 68  # 4",
    ),
    n(
        O,
        "..",
        "`a..b`: lazy range from `a` up to but excluding `b`; `a..` is unbounded, and `..b` starts at 0. Empty if `b < a`; use `.rev` to count down. `xs[..k]` is the first `k` elements.",
        "(1..4).sum  # 6",
    ),
    n(
        O,
        "..=",
        "`a..=b`: lazy range including `b`.",
        "(1..=4).sum  # 10",
    ),
    n(
        O,
        "=",
        "`x = e` binds or rebinds `x`. The left side may be a pattern (`[a, b] = e`) or an index target (`d[k] = e`). A name that exists in an enclosing block of the same function is rebound; otherwise it is local to the block.",
        "[a, b] = [1, 2]; a + b  # 3",
    ),
    n(
        O,
        "+= -= *= /= //= %= **= |= &= ^= <<= >>=",
        "`x op= e` is `x = x op e`. `d[k] += 1` reads the default of a defaulted dict.",
        "d = [:0]; d[\"a\"] += 1; d[\"a\"]  # 1",
    ),
    n(
        O,
        "[]",
        "`xs[i]` indexes a list or str; a negative `i` counts from the end. `xs[a..b]` slices. `d[k]` reads a dict: the value, the dict's default, or an error if missing.",
        "[10, 20, 30][-2..]  # [20, 30]",
    ),
    n(
        O,
        ".",
        "Member call: `a.f(b)` is `f(a, b)` and `a.f` is `f(a)`; `a.{...}` applies an inline lambda. A leading dot starts a lambda (`.expr`).",
        "[3, 1, 2].sort  # [1, 2, 3]",
    ),
    n(
        O,
        "-x",
        "Negation. Binds tighter than `*` and looser than `**`, so `-2 ** 2` is `-4`.",
        "x = 3; -x  # -3",
    ),
    n(
        S,
        "@",
        "A statement starting with `@` prints the expression after it like `print(expr)`, so a line can be marked as output at its start. It also takes an assignment and prints the value stored (`@ x += 1`).",
        "@ 1 + 1; 7  # 7",
    ),
    n(
        S,
        "@@",
        "A statement starting with `@@` writes the expression after it to stderr like `dbg(expr)`, so a line can be marked as debug output at its start. Like `@`, it also takes an assignment.",
        "@@ 1 + 1; 7  # 7",
    ),
    n(
        S,
        "?expr",
        "A statement starting with `?` checks the expression after it: nothing happens when it is true, otherwise a `check failed` error is written to stderr (a comparison shows the value of each side), the script goes on and the exit code ends up 1.",
        "? 1 + 1 == 2; 7  # 7",
    ),
    n(
        S,
        "$$",
        "The script's input as a single str; empty when no input file is given.",
        "$$  # \"\"",
    ),
    n(
        S,
        "$",
        "Implicit lambda parameters: `$` (same as `$1`), `$2`, ... The arity is the highest one used (`{$1+$2}`).",
        "[1, 2, 3].map({$ * 2})  # [2, 4, 6]",
    ),
    n(
        S,
        ".expr",
        "Leading-dot lambda: `.nums.sum` is `{$.nums.sum}`, `.*2` is `{$*2}`, `.+` is `{$1+$2}`, `.(x)` is `{$(x)}` (call each function of a list on `x`: `fs.map(.(x))`). It covers a postfix chain and at most one binary operator.",
        "[\"a\", \"bcd\"].map(.len * 2)  # [2, 6]",
    ),
    n(
        S,
        "{x: ...}",
        "Lambda: `{x: x*2}`, `{a, b: a+b}`, `{[x, y]: x+y}` (parameters are patterns). A trailing `name?` is optional and is nil when omitted (`{x, n?: x * (n ?? 2)}`). Without a header and without `$` it takes no parameters (`{42}`). A function of two or more parameters called with one list of that length spreads it: `[[1, 2]].map({a, b: a + b})`. A named lambda (assigned, or `memo`'s argument) copies the enclosing locals it uses when created; an inline one shares them. Both read and write top-level variables directly.",
        "f = {x, n?: x * (n ?? 2)}; [f(5), f(5, 3)]  # [10, 15]",
    ),
    n(
        S,
        "[...]",
        "List literal. Lists also serve as points and vectors, and match patterns of exactly their length (`[a, b] = xs`).",
        "[1, \"a\", [2]].len  # 3",
    ),
    n(
        S,
        "[k: v]",
        "Dict literal; keys are expressions (`[k: v]` uses the variable `k`). `[:]` is the empty dict and `[:v]` an empty dict whose missing keys read as `v`. Dicts iterate in insertion order, as `[k, v]` pairs.",
        "[\"a\": 1, \"b\": 2][\"b\"]  # 2",
    ),
    n(
        S,
        "&[...]",
        "Set literal; `&[]` is the empty set. Sets iterate in insertion order.",
        "&[1, 2, 2].len  # 2",
    ),
    n(
        S,
        "\"...\"",
        "String literal. `{expr}` interpolates; escapes are `\\n \\r \\t \\\\ \\\" \\{`. A character is a str of length 1.",
        "x = 4; \"x={x + 1}\"  # \"x=5\"",
    ),
    n(
        S,
        "0x1f 0b101 1.5",
        "Number literals: decimal, hex, binary and float. Integers may exceed 64 bits. A float needs a leading digit (`0.5`, not `.5`), since a leading `.` starts a lambda.",
        "0x1f + 0b101 + 1.5  # 37.5",
    ),
    n(
        S,
        "#",
        "Comment to the end of the line.",
        "1 + 2 # adds  # 3",
    ),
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
                "    {{\"kind\": {}, \"token\": {}, \"doc\": {}, \"example\": {}}}",
                json_str(n.kind.name()),
                json_str(n.token),
                json_str(n.doc),
                json_str(n.example)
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
const REF_BEGIN: &str = "<!-- reference:begin -->";
#[cfg(test)]
const REF_END: &str = "<!-- reference:end -->";
#[cfg(test)]
const SUM_BEGIN: &str = "<!-- summary:begin -->";
#[cfg(test)]
const SUM_END: &str = "<!-- summary:end -->";

/// `site/llms.txt`: the llmstxt.org index of the site, for agents.
#[cfg(test)]
fn llms_txt() -> String {
    "# Fox

> Fox is a small, dynamically typed, interpreted language for solving programming problems such as Advent of Code. A script reads one input string and prints results. This site has a language tour, recipes for common patterns, a searchable reference of keywords, operators, syntax and builtins, and the complete reference as one Markdown file.

## Docs

- [Language tour](index.html): runnable examples with their output
- [Recipes](recipes.html): runnable snippets for common patterns (parsing, grid search, shortest paths, dynamic programming), with input and output
- [Reference](reference.html): every keyword, operator, syntax form and builtin, with signature and example
- [Playground](playground.html): runs Fox in the browser. A link opens a script and its input: `playground.html#code=...&input=...` (URL-encoded text, `input` optional; the form to write by hand), or `playground.html#z=...`, the form its Share button copies: the JSON `{\"code\": ..., \"input\": ...}`, compressed with raw deflate (RFC 1951) and encoded as unpadded base64url
- [Full language reference](llms-full.txt): the spec, every reference entry and the recipes as one Markdown file
- [Registry as JSON](fox-docs.json): the same entries, machine-readable
"
    .to_string()
}

/// The recipes of `site/recipes.html` as Markdown, in page order: title, description, the script,
/// then its input and output.
#[cfg(test)]
fn recipes_markdown(read_lf: fn(&str) -> String) -> String {
    let page = read_lf("site/recipes.html");
    let mut out = String::new();
    for name in page.split("<!-- recipe:").skip(1) {
        let name = &name[..name.find(" -->").unwrap()];
        let text = read_lf(&format!("site/recipes/{name}.fox"));
        // The script, then `#== input` / `#== output` blocks whose lines carry a `# ` prefix.
        let (script, blocks) = text.split_once("#== ").unwrap_or((&text, ""));
        let header: Vec<_> = script.lines().map_while(|l| l.strip_prefix("# ")).collect();
        let code = script
            .lines()
            .skip(header.len())
            .collect::<Vec<_>>()
            .join("\n");
        let mut lines = header.into_iter();
        let _ = writeln!(out, "\n### {}\n", lines.next().unwrap());
        let desc: Vec<_> = lines.collect();
        if !desc.is_empty() {
            let _ = writeln!(out, "{}\n", desc.join(" "));
        }
        let _ = writeln!(out, "```fox\n{}\n```", code.trim());
        for block in blocks.split("#== ").filter(|b| !b.is_empty()) {
            let (label, body) = block.split_once('\n').unwrap();
            let body: Vec<_> = body
                .lines()
                .map(|l| l.strip_prefix("# ").or(l.strip_prefix('#')).unwrap())
                .collect();
            let _ = writeln!(out, "\n{}:\n\n```\n{}\n```", label.trim(), body.join("\n"));
        }
    }
    out
}

/// `site/llms-full.txt`: the spec (which embeds the builtins), the keyword, operator and syntax
/// entries, which the spec does not list, and the recipes, as one Markdown file.
#[cfg(test)]
fn llms_full(spec: &str, read_lf: fn(&str) -> String) -> String {
    let mut out = spec.trim_end().to_string();
    out.push_str("\n\n## Keywords, operators and syntax\n");
    for kind in [Kind::Keywords, Kind::Operators, Kind::Syntax] {
        let _ = write!(out, "\n### {}\n\n", kind.name());
        for n in NOTES.iter().filter(|n| n.kind.name() == kind.name()) {
            let _ = writeln!(out, "- `{}`: {}", n.token, n.doc);
            let _ = writeln!(out, "  Example: `{}`", n.example);
        }
    }
    out.push_str("\n## Recipes\n\nRunnable patterns; copy and adapt.\n");
    out.push_str(&recipes_markdown(read_lf));
    out
}

/// Anchor id of a group's heading on the reference page.
#[cfg(test)]
fn group_id(group: &str) -> String {
    format!("g-{}", group.to_lowercase().replace(' ', "-"))
}

/// The entry count, the table of contents and the machine-readable links of `site/reference.html`,
/// markers included. Without JavaScript this is all the header the page has; `app.js` keeps the
/// count live while filtering and replaces the contents with the filter chips.
#[cfg(test)]
fn summary_html() -> String {
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let notes = |kind: Kind| {
        NOTES
            .iter()
            .filter(|n| n.kind.name() == kind.name())
            .count()
    };
    let builtins: usize = super::AREAS.iter().map(|(_, bs)| bs.len()).sum();
    let mut out = format!("{SUM_BEGIN}\n");
    let _ = writeln!(
        out,
        "<div class=\"count\" id=\"count\" aria-live=\"polite\">{}, {}, {}, {}</div>",
        plural(builtins, "builtin", "builtins"),
        plural(notes(Kind::Keywords), "keyword", "keywords"),
        plural(notes(Kind::Operators), "operator", "operators"),
        plural(notes(Kind::Syntax), "syntax entry", "syntax entries"),
    );
    out.push_str("<nav class=\"toc\" id=\"toc\" aria-label=\"Sections\">");
    let groups = [Kind::Keywords, Kind::Operators, Kind::Syntax]
        .map(Kind::name)
        .into_iter()
        .chain(super::AREAS.iter().map(|(area, _)| *area));
    for (i, g) in groups.enumerate() {
        let sep = if i == 0 { "" } else { " " };
        let _ = write!(out, "{sep}<a href=\"#{}\">{g}</a>", group_id(g));
    }
    out.push_str("</nav>\n");
    out.push_str(
        "<p class=\"count\">Machine-readable: <a href=\"fox-docs.json\">fox-docs.json</a>, <a href=\"llms.txt\">llms.txt</a></p>\n",
    );
    out.push_str(SUM_END);
    out
}

#[cfg(test)]
fn html_esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The static entry list of `site/reference.html`, markers included: what readers without
/// JavaScript (and crawlers) get. `app.js` replaces it with the searchable, highlighted cards.
#[cfg(test)]
fn reference_html() -> String {
    let card = |out: &mut String, name: &str, group: &str, sig: &str, doc: &str, example: &str| {
        // Backtick spans become <code>, as `renderDoc` does in app.js.
        let doc: String = html_esc(doc)
            .split('`')
            .enumerate()
            .map(|(i, part)| {
                if i % 2 == 1 {
                    format!("<code>{part}</code>")
                } else {
                    part.to_string()
                }
            })
            .collect();
        let _ = write!(
            out,
            "<article class=\"b\"><header><span class=\"name\">{}</span><span class=\"badge area\">{}</span></header>",
            html_esc(name),
            html_esc(group)
        );
        if !sig.is_empty() {
            let _ = write!(out, "<div class=\"sig\">{}</div>", html_esc(sig));
        }
        let _ = writeln!(
            out,
            "<div class=\"doc\">{doc}</div><div class=\"ex\"><pre><code>{}</code></pre></div></article>",
            html_esc(example)
        );
    };
    let mut out = format!(
        "{REF_BEGIN}\n<!-- Generated from the registry in `src/builtins`; edit the docs there and run `just docs`. -->\n"
    );
    for kind in [Kind::Keywords, Kind::Operators, Kind::Syntax] {
        let _ = writeln!(
            out,
            "<h3 class=\"area-h\" id=\"{}\">{}</h3><div class=\"bgrid\">",
            group_id(kind.name()),
            kind.name()
        );
        for n in NOTES.iter().filter(|n| n.kind.name() == kind.name()) {
            card(&mut out, n.token, kind.name(), "", n.doc, n.example);
        }
        out.push_str("</div>\n");
    }
    for (area, builtins) in super::AREAS {
        let _ = writeln!(
            out,
            "<h3 class=\"area-h\" id=\"{}\">{area}</h3><div class=\"bgrid\">",
            group_id(area)
        );
        for b in *builtins {
            card(&mut out, b.name, area, b.sig, &full_doc(b), b.example);
        }
        out.push_str("</div>\n");
    }
    out.push_str(REF_END);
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
            let first_optional = params.iter().position(|p| p.ends_with('?'));
            assert!(
                first_optional.is_none_or(|i| params[i..].iter().all(|p| p.ends_with('?'))),
                "`{}`: optional parameters must come last",
                b.name
            );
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

    /// Checks `name(p: type, ...) → type` against the vocabulary and returns the parameter names
    /// (an optional parameter keeps its `?`).
    /// Types: `T | T`, `name[T, ...]`, a pair `[T, T]`, or a function shape `x → T` /
    /// `(a, b) → T` whose parameter names are free-form (they only label the callback's
    /// arguments). Everything else in a type position must be a vocabulary word.
    fn check_sig(sig: &str) -> Result<Vec<String>, String> {
        let mut p = SigParser { rest: sig };
        p.ident()?;
        p.eat("(")?;
        let mut names = Vec::new();
        if !p.peek(")") {
            loop {
                let mut name = p.ident()?.to_string();
                if p.rest.starts_with('?') {
                    p.eat("?")?;
                    name.push('?');
                }
                names.push(name);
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
            loop {
                // A function shape (`(names) →` or `name →`) takes the rest of the union as its result.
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
        assert!(check_sig("f(x: any | a → bool) → num").is_ok());
        assert!(check_sig("f(x: lst) → num").is_err());
        assert!(check_sig("f(x: num) → string").is_err());
        assert!(check_sig("f(x: num)").is_err());
        assert!(check_sig("f(x) → num").is_err());
        assert_eq!(check_sig("f(x: num, g?: fn) → num").unwrap(), ["x", "g?"]);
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
        // The closing bracket is on its own line so an example may end in a `#` comment.
        let src = format!("{setup}\n[{last}\n].print\n");
        let (toks, lex_errs) = lexer::lex(&src);
        if let Some(e) = lex_errs.first() {
            return Err(e.render("example", &src, false));
        }
        let prog = parser::parse(&src, toks).map_err(|e| e[0].render("example", &src, false))?;
        let buf = Rc::new(RefCell::new(Vec::new()));
        let mut interp = Interp::new(
            String::new(),
            Box::new(Capture(buf.clone())),
            Box::new(std::io::stderr()),
        );
        interp.set_source(&src);
        interp
            .run(&prog)
            .map_err(|e| e.render("example", &src, false))?;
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
    fn note_examples_produce_their_stated_result() {
        let mut failures = Vec::new();
        for note in NOTES {
            let (code, want) = note
                .example
                .split_once("  # ")
                .unwrap_or_else(|| panic!("`{}`: example needs `  # result`", note.token));
            match eval(code) {
                Ok(got) if got == want => {}
                Ok(got) => failures.push(format!(
                    "`{}`: `{code}` gave {got}, want {want}",
                    note.token
                )),
                Err(e) => failures.push(format!("`{}`: `{code}` failed:\n{e}", note.token)),
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn note_tokens_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for note in NOTES {
            for t in note.token.split(' ') {
                assert!(seen.insert(t), "token `{t}` is documented twice");
            }
        }
    }

    #[test]
    fn extension_docs_are_current() {
        check_generated("editors/vscode/fox-docs.json", &json());
    }

    /// Replaces the `begin..end` span of `page`, markers included, with `generated`.
    fn splice(page: &str, begin: &str, end: &str, generated: String) -> String {
        let (b, e) = (
            page.find(begin)
                .unwrap_or_else(|| panic!("`{begin}` in page")),
            page.find(end).unwrap_or_else(|| panic!("`{end}` in page")),
        );
        format!("{}{generated}{}", &page[..b], &page[e + end.len()..])
    }

    #[test]
    fn site_reference_list_is_current() {
        let page = read_lf("site/reference.html");
        let page = splice(&page, SUM_BEGIN, SUM_END, summary_html());
        let want = splice(&page, REF_BEGIN, REF_END, reference_html());
        check_generated("site/reference.html", &want);
    }

    #[test]
    fn llms_txt_is_current() {
        check_generated("site/llms.txt", &llms_txt());
    }

    /// One test for both: `llms-full.txt` embeds the spec, so building it from the regenerated
    /// spec, not the file a parallel test may be rewriting, lets one `just docs` run suffice.
    #[test]
    fn spec_and_llms_full_are_current() {
        let spec = read_lf("docs/spec.md");
        let (b, e) = (
            spec.find(BEGIN).expect("begin marker in spec"),
            spec.find(END).expect("end marker in spec"),
        );
        let want = format!("{}{}{}", &spec[..b], markdown(), &spec[e + END.len()..]);
        check_generated("docs/spec.md", &want);
        check_generated("site/llms-full.txt", &llms_full(&want, read_lf));
    }
}
