//! Diagnostics: byte spans, rustc-style rendering and name suggestions.

use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Span { start, end }
    }

    /// Smallest span covering both.
    pub fn to(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Label {
    pub span: Span,
    pub text: Option<String>,
    pub primary: bool,
}

/// One call on the path to a runtime error.
#[derive(Clone, Debug)]
pub struct TraceFrame {
    pub name: String,
    pub site: Span,
    /// The builtin that called this function back (`map`, `fold`, ...), if any.
    pub via: Option<&'static str>,
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub msg: String,
    pub labels: Vec<Label>,
    pub hints: Vec<String>,
    /// Innermost call first.
    pub trace: Vec<TraceFrame>,
    /// Reported without stopping the script.
    pub warning: bool,
}

impl Diag {
    pub fn new(msg: impl Into<String>, span: Span) -> Self {
        Diag {
            msg: msg.into(),
            labels: vec![Label {
                span,
                text: None,
                primary: true,
            }],
            hints: Vec::new(),
            trace: Vec::new(),
            warning: false,
        }
    }

    pub fn warning(msg: impl Into<String>, span: Span) -> Self {
        Diag {
            warning: true,
            ..Diag::new(msg, span)
        }
    }

    /// Secondary labeled span.
    pub fn label(mut self, span: Span, text: impl Into<String>) -> Self {
        self.labels.push(Label {
            span,
            text: Some(text.into()),
            primary: false,
        });
        self
    }

    /// Text for the primary span.
    pub fn primary_text(mut self, text: impl Into<String>) -> Self {
        if let Some(l) = self.labels.iter_mut().find(|l| l.primary) {
            l.text = Some(text.into());
        }
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hints.push(hint.into());
        self
    }

    pub fn primary_span(&self) -> Span {
        self.labels
            .iter()
            .find(|l| l.primary)
            .map(|l| l.span)
            .unwrap_or_default()
    }

    /// `color` wraps pieces in ANSI escapes without moving any text: stripped, the output is the
    /// plain rendering (editors match `error:` and `-->` on the stripped text).
    pub fn render(&self, file: &str, src: &str, color: bool) -> String {
        let paint = |code: &str, s: &str| -> String {
            if color && !s.is_empty() {
                format!("\x1b[{code}m{s}\x1b[0m")
            } else {
                s.to_string()
            }
        };
        // Text cells with their SGR code ("" for none), trailing blanks trimmed, run-coalesced.
        let paint_cells = |cells: &[(char, &str)]| -> String {
            let end = cells.iter().rposition(|c| c.0 != ' ').map_or(0, |i| i + 1);
            let mut out = String::new();
            let mut i = 0;
            while i < end {
                let code = cells[i].1;
                let mut run = String::new();
                while i < end && cells[i].1 == code {
                    run.push(cells[i].0);
                    i += 1;
                }
                out += &if code.is_empty() {
                    run
                } else {
                    paint(code, &run)
                };
            }
            out
        };
        const BLUE: &str = "1;34";
        const RED: &str = "1;31";
        const YELLOW: &str = "1;33";
        let main = if self.warning { YELLOW } else { RED };
        let bar = paint(BLUE, "|");
        let ind = LineIndex::new(src);
        let primary = self.primary_span();
        let (pl, pc) = ind.line_col(src, primary.start);

        // Labels per line (clipped to the first line of multi-line spans).
        struct Ann {
            start: usize,
            end: usize,
            primary: bool,
            text: Option<String>,
        }
        impl Ann {
            fn code(&self, main: &'static str) -> &'static str {
                if self.primary { main } else { BLUE }
            }
        }
        let mut lines: Vec<(usize, Vec<Ann>)> = Vec::new();
        for l in &self.labels {
            let (ln, _) = ind.line_col(src, l.span.start);
            let (ls, le) = ind.line_range(src, ln);
            let text = &src[ls..le];
            let s = disp_col(text, l.span.start - ls);
            let e_off = l.span.end.min(le).max(l.span.start) - ls;
            let e = disp_col(text, e_off).max(s + 1);
            let ann = Ann {
                start: s,
                end: e,
                primary: l.primary,
                text: l.text.clone(),
            };
            match lines.iter_mut().find(|(n, _)| *n == ln) {
                Some((_, v)) => v.push(ann),
                None => lines.push((ln, vec![ann])),
            }
        }
        lines.sort_by_key(|(n, _)| *n);

        let max_line = lines.last().map(|(n, _)| *n).unwrap_or(pl);
        let w = max_line.to_string().len();
        let pad = " ".repeat(w);

        let mut out = String::new();
        let _ = writeln!(
            out,
            "{}{}",
            paint(main, if self.warning { "warning" } else { "error" }),
            paint("1", &format!(": {}", self.msg))
        );
        let _ = writeln!(out, "{pad}{} {file}:{pl}:{pc}", paint(BLUE, "-->"));
        let _ = writeln!(out, "{pad} {bar}");
        let mut prev: Option<usize> = None;
        for (ln, mut anns) in lines {
            if let Some(p) = prev
                && ln > p + 1
            {
                let _ = writeln!(out, "...");
            }
            prev = Some(ln);
            let (ls, le) = ind.line_range(src, ln);
            let shown = src[ls..le].replace('\t', "    ");
            let shown = shown.trim_end_matches('\r');
            let num = paint(BLUE, &format!("{ln:>w$}"));
            let _ = writeln!(out, "{num} {bar} {shown}");
            anns.sort_by_key(|a| a.start);

            let width = anns.iter().map(|a| a.end).max().unwrap_or(0);
            let mut row: Vec<(char, &str)> = vec![(' ', ""); width];
            for a in &anns {
                for c in &mut row[a.start..a.end] {
                    // A primary mark is never overwritten by a secondary one.
                    if a.primary {
                        *c = ('^', a.code(main));
                    } else if c.0 == ' ' {
                        *c = ('-', a.code(main));
                    }
                }
            }
            let last = anns.len() - 1;
            let inline = anns[last].text.is_some();
            if inline {
                row.push((' ', ""));
                let code = anns[last].code(main);
                row.extend(
                    anns[last]
                        .text
                        .as_deref()
                        .unwrap()
                        .chars()
                        .map(|c| (c, code)),
                );
            }
            let _ = writeln!(out, "{pad} {bar} {}", paint_cells(&row));

            let pending: Vec<&Ann> = anns[..if inline { last } else { anns.len() }]
                .iter()
                .filter(|a| a.text.is_some())
                .collect();
            if !pending.is_empty() {
                let bars = |upto: usize| {
                    let mut s: Vec<(char, &str)> = Vec::new();
                    for a in &pending[..upto] {
                        while s.len() < a.start {
                            s.push((' ', ""));
                        }
                        s.push(('|', a.code(main)));
                    }
                    s
                };
                let _ = writeln!(out, "{pad} {bar} {}", paint_cells(&bars(pending.len())));
                for i in (0..pending.len()).rev() {
                    let mut s = bars(i);
                    while s.len() < pending[i].start {
                        s.push((' ', ""));
                    }
                    let code = pending[i].code(main);
                    s.extend(
                        pending[i]
                            .text
                            .as_deref()
                            .unwrap()
                            .chars()
                            .map(|c| (c, code)),
                    );
                    let _ = writeln!(out, "{pad} {bar} {}", paint_cells(&s));
                }
            }
        }
        let eq = paint(BLUE, "=");
        for h in &self.hints {
            let _ = writeln!(
                out,
                "{pad} {eq} {} {h}",
                paint("1;36", "hint") + &paint("36", ":")
            );
        }
        for (name, count, site, via) in collapse_trace(&self.trace) {
            let (l, c) = ind.line_col(src, site.start);
            let times = if count > 1 {
                format!(" (×{count})")
            } else {
                String::new()
            };
            let by = via.map(|b| format!("by {b} ")).unwrap_or_default();
            let _ = writeln!(out, "{pad} {eq} in {name}{times}, called {by}at {l}:{c}");
        }
        out
    }
}

/// Color is used on a terminal unless `NO_COLOR` is set; the one rule for every stream.
pub fn use_color(is_terminal: bool) -> bool {
    is_terminal && std::env::var_os("NO_COLOR").is_none()
}

/// SGR for check reports and the failed-check count: distinct from the red of errors.
pub const CHECK_COLOR: &str = "35";

/// A failed `?` check: header with location, the statement, then `source = value` rows with the
/// `=` aligned. Not a `Diag`: it is no error and has no frame.
pub fn render_check(
    file: &str,
    (line, col): (usize, usize),
    text: &str,
    rows: &[(String, String)],
    color: bool,
) -> String {
    let paint = |code: &str, s: &str| {
        if color {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    };
    let mut out = format!(
        "{}  {}\n  ? {text}\n",
        paint("1;35", "\u{2717} check"),
        paint(CHECK_COLOR, &format!("{file}:{line}:{col}"))
    );
    let width = rows.iter().map(|r| r.0.chars().count()).max().unwrap_or(0);
    for (src, value) in rows {
        let pad = " ".repeat(width - src.chars().count());
        out += &format!("    {}{pad} = {}\n", paint("2", src), paint("1", value));
    }
    out
}

/// Merges consecutive frames of the same function; the innermost call site is kept.
fn collapse_trace(trace: &[TraceFrame]) -> Vec<(String, usize, Span, Option<&'static str>)> {
    let mut out = Vec::new();
    for f in trace {
        match out.last_mut() {
            Some((n, c, _, v)) if *n == f.name && *v == f.via => *c += 1,
            _ => out.push((f.name.clone(), 1, f.site, f.via)),
        }
    }
    out
}

/// Byte offsets of line starts.
struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    fn new(src: &str) -> Self {
        let mut starts = vec![0];
        starts.extend(src.match_indices('\n').map(|(i, _)| i + 1));
        LineIndex { starts }
    }

    /// 1-based line and character column of a byte offset.
    fn line_col(&self, src: &str, off: usize) -> (usize, usize) {
        let off = off.min(src.len());
        let line = self.starts.partition_point(|&s| s <= off);
        let start = self.starts[line - 1];
        (line, src[start..off].chars().count() + 1)
    }

    /// Byte range of a 1-based line, without its newline.
    fn line_range(&self, src: &str, line: usize) -> (usize, usize) {
        let s = self.starts[line - 1];
        let e = self
            .starts
            .get(line)
            .map(|&n| n - 1)
            .unwrap_or(src.len())
            .max(s);
        (s, e)
    }
}

/// Display column of a byte offset in a line (tabs render as 4 spaces).
fn disp_col(line: &str, off: usize) -> usize {
    line[..off.min(line.len())]
        .chars()
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum()
}

pub fn line_col(src: &str, off: usize) -> (usize, usize) {
    LineIndex::new(src).line_col(src, off)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Closest candidate within a length-scaled edit distance.
pub fn closest<'a>(name: &str, cands: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let limit = match name.chars().count() {
        0..=1 => 0,
        2..=3 => 1,
        4..=6 => 2,
        _ => 3,
    };
    let mut best: Option<(usize, &str)> = None;
    for c in cands {
        if c == name || c.starts_with('$') {
            continue;
        }
        let d = edit_distance(name, c);
        if d <= limit && best.is_none_or(|(bd, bc)| d < bd || (d == bd && c < bc)) {
            best = Some((d, c));
        }
    }
    best.map(|(_, c)| c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_only_adds_escapes() {
        let src = "x = foo(1,\n  bar)\n";
        let d = Diag::new("bad call", Span::new(4, 7))
            .primary_text("here")
            .label(Span::new(8, 9), "one")
            .label(Span::new(13, 16), "two")
            .hint("try again");
        let plain = d.render("a.fox", src, false);
        let colored = d.render("a.fox", src, true);
        assert!(colored.contains('\x1b'));
        let mut stripped = String::new();
        let mut chars = colored.chars();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                chars.by_ref().find(|&c| c == 'm');
            } else {
                stripped.push(c);
            }
        }
        assert_eq!(stripped, plain);
    }
}
