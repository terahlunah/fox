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

/// Compares by line position (outputs are a line or two, a diff would add nothing). `run_ok` is
/// false when the run errored: the lines are still shown, but the status is Failed.
/// Returns the status and the rendered report, the status line included.
pub fn compare(actual: &str, expected: &str, run_ok: bool, color: bool) -> (Status, String) {
    let paint = |code: &str, s: &str| {
        if color {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    };
    let (actual, expected) = (lines(actual), lines(expected));
    let mut report = String::new();
    let (mut mismatch, mut unchecked) = (false, false);
    for i in 0..actual.len().max(expected.len()) {
        match (actual.get(i), expected.get(i)) {
            (Some(a), Some(e)) if a == e => report += &paint("32", &format!("✓ {a}")),
            (Some(a), Some(e)) => {
                mismatch = true;
                report += &paint("31", &format!("- {e}"));
                report += &format!("\n+ {a}");
            }
            (Some(a), None) => {
                unchecked = true;
                report += &paint("33", &format!("? {a}"));
            }
            (None, Some(e)) => {
                mismatch = true;
                report += &paint("31", &format!("- {e}"));
            }
            (None, None) => unreachable!(),
        }
        report.push('\n');
    }
    let (status, name, code) = if mismatch || !run_ok {
        (Status::Failed, "Failed", "1;31")
    } else if unchecked {
        (Status::Partial, "Partial", "1;33")
    } else {
        (Status::Passed, "Passed", "1;32")
    };
    report += &paint(code, name);
    report.push('\n');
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
            (Status::Passed, "✓ 3\n✓ 4\nPassed\n".into())
        );
    }

    #[test]
    fn normalizes_crlf_and_trailing_whitespace() {
        assert_eq!(plain("3\n4", "3\r\n4\r\n\r\n  \n").0, Status::Passed);
        assert_eq!(plain("", "\n").0, Status::Passed);
    }

    #[test]
    fn partial_when_output_has_unchecked_lines() {
        assert_eq!(
            plain("3\n4\n", "3\n"),
            (Status::Partial, "✓ 3\n? 4\nPartial\n".into())
        );
        assert_eq!(plain("3", "").0, Status::Partial);
    }

    #[test]
    fn failed_on_mismatch() {
        assert_eq!(
            plain("3\n5\n", "3\n4\n"),
            (Status::Failed, "✓ 3\n- 4\n+ 5\nFailed\n".into())
        );
    }

    #[test]
    fn failed_on_missing_line_or_run_error() {
        assert_eq!(
            plain("3", "3\n4"),
            (Status::Failed, "✓ 3\n- 4\nFailed\n".into())
        );
        assert_eq!(compare("3", "3", false, false).0, Status::Failed);
    }

    #[test]
    fn colors() {
        assert_eq!(
            compare("1", "1", true, true).1,
            "\x1b[32m✓ 1\x1b[0m\n\x1b[1;32mPassed\x1b[0m\n"
        );
    }
}
