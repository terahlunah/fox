//! `fox expect`: pure comparison and rendering of a run's output against an expected answer.

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Status {
    Passed,
    Partial,
    Failed,
}

/// CRLF to LF, then the end of the whole text trimmed; no lines at all for an empty text.
fn lines(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n");
    let text = text.trim_end();
    if text.is_empty() {
        return Vec::new();
    }
    text.split('\n').map(str::to_string).collect()
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Status::Passed => "Passed",
            Status::Partial => "Partial",
            Status::Failed => "Failed",
        }
    }

    /// SGR code of the status color.
    pub fn code(self) -> &'static str {
        match self {
            Status::Passed => "32",
            Status::Partial => "33",
            Status::Failed => "31",
        }
    }
}

/// Compares by line position (outputs are a line or two, a diff would add nothing). `run_ok` is
/// false when the run errored: the lines are still shown, but the status is Failed.
/// Returns the status and the numbered per-line report (no status line: the caller puts it in
/// a rule). Expected lines the output has not reached yet are Partial, extra output lines Failed;
/// no output at all against a non-empty expectation is Failed, since nothing matched.
pub fn compare(actual: &str, expected: &str, run_ok: bool, color: bool) -> (Status, String) {
    let paint = |code: &str, s: &str| {
        if color {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    };
    let (actual, expected) = (lines(actual), lines(expected));
    let count = actual.len().max(expected.len());
    let w = count.to_string().len();
    // Continuation lines align under the text after "<mark> <number>  ".
    let indent = " ".repeat(w + 4);
    let mut report = String::new();
    let mut failed = !run_ok || (actual.is_empty() && !expected.is_empty());
    let mut missing = false;
    for i in 0..count {
        let n = format!("{:>w$}", i + 1);
        match (actual.get(i), expected.get(i)) {
            (Some(a), Some(e)) if a == e => report += &paint("32", &format!("\u{2713} {n}  {a}")),
            (Some(a), Some(e)) => {
                failed = true;
                report += &paint("31", &format!("\u{2717} {n}  expected {e}"));
                report += &format!("\n{indent}got      {a}");
            }
            (Some(a), None) => {
                failed = true;
                report += &paint("31", &format!("\u{2717} {n}  unexpected {a}"));
            }
            (None, Some(e)) => {
                missing = true;
                report += &paint("33", &format!("\u{2026} {n}  {e}"));
            }
            (None, None) => unreachable!(),
        }
        report.push('\n');
    }
    let status = if failed {
        Status::Failed
    } else if missing {
        Status::Partial
    } else {
        Status::Passed
    };
    (status, report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(actual: &str, expected: &str) -> (Status, String) {
        compare(actual, expected, true, false)
    }

    #[test]
    fn passed() {
        assert_eq!(
            plain("3\n4\n", "3\n4"),
            (Status::Passed, "\u{2713} 1  3\n\u{2713} 2  4\n".into())
        );
    }

    #[test]
    fn normalizes_crlf_and_trailing_whitespace() {
        assert_eq!(plain("3\n4", "3\r\n4\r\n\r\n  \n").0, Status::Passed);
        assert_eq!(plain("", "\n"), (Status::Passed, String::new()));
    }

    #[test]
    fn partial_when_expected_lines_are_not_output_yet() {
        assert_eq!(
            plain("3\n", "3\n4\n"),
            (Status::Partial, "\u{2713} 1  3\n\u{2026} 2  4\n".into())
        );
    }

    #[test]
    fn failed_without_output() {
        assert_eq!(
            plain("", "3\n4"),
            (Status::Failed, "\u{2026} 1  3\n\u{2026} 2  4\n".into())
        );
    }

    #[test]
    fn failed_on_mismatch_aligned_and_padded() {
        let expected = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10";
        let actual = "1\n2\n3\n4\n5\n6\n7\n8\n9\n11";
        let (status, report) = plain(actual, expected);
        assert_eq!(status, Status::Failed);
        assert!(report.ends_with("\u{2717} 10  expected 10\n      got      11\n"));
        assert!(report.starts_with("\u{2713}  1  1\n"));
    }

    #[test]
    fn failed_on_extra_output_or_run_error() {
        assert_eq!(
            plain("3\n4", "3"),
            (
                Status::Failed,
                "\u{2713} 1  3\n\u{2717} 2  unexpected 4\n".into()
            )
        );
        assert_eq!(plain("3", "").0, Status::Failed);
        assert_eq!(compare("3", "3", false, false).0, Status::Failed);
        assert_eq!(compare("", "3", false, false).0, Status::Failed);
    }

    #[test]
    fn colors() {
        assert_eq!(
            compare("1\n2", "1\n3\n4", true, true).1,
            "\x1b[32m\u{2713} 1  1\x1b[0m\n\x1b[31m\u{2717} 2  expected 3\x1b[0m\n     got      2\n\x1b[33m\u{2026} 3  4\x1b[0m\n"
        );
    }
}
