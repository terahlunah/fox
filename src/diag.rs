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
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub msg: String,
    pub labels: Vec<Label>,
    pub hints: Vec<String>,
    /// Innermost call first.
    pub trace: Vec<TraceFrame>,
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
            .or(self.labels.first())
            .map(|l| l.span)
            .unwrap_or_default()
    }

    pub fn render(&self, file: &str, src: &str) -> String {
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
        let _ = writeln!(out, "error: {}", self.msg);
        let _ = writeln!(out, "{pad}--> {file}:{pl}:{pc}");
        let _ = writeln!(out, "{pad} |");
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
            let _ = writeln!(out, "{ln:>w$} | {shown}");
            anns.sort_by_key(|a| a.start);

            let width = anns.iter().map(|a| a.end).max().unwrap_or(0);
            let mut row = vec![' '; width];
            for a in &anns {
                for c in &mut row[a.start..a.end] {
                    // A primary mark is never overwritten by a secondary one.
                    if a.primary {
                        *c = '^';
                    } else if *c == ' ' {
                        *c = '-';
                    }
                }
            }
            let mut first: String = row.into_iter().collect();
            let last = anns.len() - 1;
            let inline = anns[last].text.is_some();
            if inline {
                first.push(' ');
                first.push_str(anns[last].text.as_deref().unwrap());
            }
            let _ = writeln!(out, "{pad} | {}", first.trim_end());

            let pending: Vec<&Ann> = anns[..if inline { last } else { anns.len() }]
                .iter()
                .filter(|a| a.text.is_some())
                .collect();
            if !pending.is_empty() {
                let bars = |upto: usize| {
                    let mut s = String::new();
                    for a in &pending[..upto] {
                        while s.chars().count() < a.start {
                            s.push(' ');
                        }
                        s.push('|');
                    }
                    s
                };
                let _ = writeln!(out, "{pad} | {}", bars(pending.len()));
                for i in (0..pending.len()).rev() {
                    let mut s = bars(i);
                    while s.chars().count() < pending[i].start {
                        s.push(' ');
                    }
                    s.push_str(pending[i].text.as_deref().unwrap());
                    let _ = writeln!(out, "{pad} | {s}");
                }
            }
        }
        for h in &self.hints {
            let _ = writeln!(out, "{pad} = hint: {h}");
        }
        for (name, count, site) in collapse_trace(&self.trace) {
            let (l, c) = ind.line_col(src, site.start);
            let times = if count > 1 {
                format!(" (×{count})")
            } else {
                String::new()
            };
            let _ = writeln!(out, "{pad} = in {name}{times}, called at {l}:{c}");
        }
        out
    }
}

/// Merges consecutive frames of the same function; the innermost call site is kept.
fn collapse_trace(trace: &[TraceFrame]) -> Vec<(String, usize, Span)> {
    let mut out: Vec<(String, usize, Span)> = Vec::new();
    for f in trace {
        match out.last_mut() {
            Some((n, c, _)) if *n == f.name => *c += 1,
            _ => out.push((f.name.clone(), 1, f.site)),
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

/// Color is used on a terminal unless `NO_COLOR` is set; the one rule for every stream.
pub fn use_color(is_terminal: bool) -> bool {
    is_terminal && std::env::var_os("NO_COLOR").is_none()
}
