//! Golden tests: every `tests/cases/*.fox` is run through the `fox` binary and compared with the
//! `#== output` / `#== error` block at the end of the file. `FOX_BLESS=1` rewrites that block.
//! A successful run's stderr (`dbg`) is compared with an optional `#== stderr` block.
//!
//! File layout: the script, then optional blocks introduced by `#== input`, `#== output`,
//! `#== stderr` and `#== error`. Block lines are prefixed `# ` (or `#` when empty).

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Default)]
struct Case {
    script: String,
    input: Option<String>,
    output: Option<String>,
    stderr: Option<String>,
    error: Option<String>,
}

fn parse_case(text: &str) -> Case {
    let mut case = Case::default();
    let mut script = String::new();
    let mut current: Option<(String, String)> = None;
    let finish = |case: &mut Case, block: Option<(String, String)>| {
        if let Some((name, body)) = block {
            match name.as_str() {
                "input" => case.input = Some(body),
                "output" => case.output = Some(body),
                "stderr" => case.stderr = Some(body),
                "error" => case.error = Some(body),
                other => panic!("unknown block `#== {other}`"),
            }
        }
    };
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("#== ") {
            finish(&mut case, current.take());
            current = Some((name.trim().to_string(), String::new()));
        } else if let Some((_, body)) = &mut current {
            let content = line
                .strip_prefix("# ")
                .or_else(|| line.strip_prefix('#'))
                .unwrap_or_else(|| panic!("block line must start with `#`: {line:?}"));
            body.push_str(content);
            body.push('\n');
        } else {
            script.push_str(line);
            script.push('\n');
        }
    }
    finish(&mut case, current.take());
    case.script = script;
    case
}

fn block(name: &str, body: &str) -> String {
    let mut s = format!("#== {name}\n");
    for line in body.lines() {
        if line.is_empty() {
            s.push_str("#\n");
        } else {
            s.push_str(&format!("# {line}\n"));
        }
    }
    s
}

fn render(case: &Case) -> String {
    let mut s = case.script.clone();
    for (name, body) in [
        ("input", &case.input),
        ("output", &case.output),
        ("stderr", &case.stderr),
        ("error", &case.error),
    ] {
        if let Some(b) = body {
            s.push_str(&block(name, b));
        }
    }
    s
}

struct Run {
    stdout: String,
    stderr: String,
    code: i32,
}

/// `input` is piped through `fox script.fox -`; without it the script runs with an empty `$$`.
fn run(dir: &Path, file: &str, input: Option<&str>) -> Run {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fox"));
    cmd.arg(file);
    if input.is_some() {
        cmd.arg("-");
    }
    let mut child = cmd
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn fox");
    let mut stdin = child.stdin.take().unwrap();
    let input = input.unwrap_or_default().to_string();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let out = child.wait_with_output().expect("wait for fox");
    writer.join().unwrap();
    Run {
        stdout: String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        stderr: String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n"),
        code: out.status.code().unwrap_or(-1),
    }
}

fn diff(expected: &str, actual: &str) -> String {
    let (e, a): (Vec<_>, Vec<_>) = (expected.lines().collect(), actual.lines().collect());
    let mut s = String::new();
    for i in 0..e.len().max(a.len()) {
        match (e.get(i), a.get(i)) {
            (Some(x), Some(y)) if x == y => s.push_str(&format!("    {x}\n")),
            (x, y) => {
                if let Some(x) = x {
                    s.push_str(&format!("  - {x}\n"));
                }
                if let Some(y) = y {
                    s.push_str(&format!("  + {y}\n"));
                }
            }
        }
    }
    s
}

#[test]
fn golden_cases() {
    // `site/tour` holds the snippets the website shows, so they cannot drift from the interpreter.
    let dirs: Vec<PathBuf> = [["tests", "cases"], ["site", "tour"]]
        .iter()
        .map(|rel| {
            let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            dir.extend(rel);
            dir
        })
        .collect();
    let bless = std::env::var_os("FOX_BLESS").is_some();
    let mut files: Vec<_> = dirs
        .iter()
        .flat_map(|dir| fs::read_dir(dir).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "fox"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no cases found");

    let mut failures = Vec::new();
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        let mut case = parse_case(&text);
        let got = run(path.parent().unwrap(), &name, case.input.as_deref());

        if bless {
            let failed = got.code != 0;
            case.output = (!failed || !got.stdout.is_empty()).then(|| got.stdout.clone());
            case.error = failed.then(|| got.stderr.clone());
            case.stderr = (!failed && !got.stderr.is_empty()).then(|| got.stderr.clone());
            let new = render(&case);
            if new != text {
                fs::write(&path, new).unwrap();
            }
            continue;
        }

        let mut problems = String::new();
        match (&case.error, &case.output) {
            (None, None) => problems.push_str("  missing `#== output` or `#== error` block\n"),
            (None, Some(_)) if got.code != 0 => {
                problems.push_str(&format!(
                    "  expected success, got exit code {}\n{}",
                    got.code, got.stderr
                ));
            }
            (Some(_), _) if got.code != 1 => {
                problems.push_str(&format!("  expected exit code 1, got {}\n", got.code));
            }
            _ => {}
        }
        if let Some(out) = &case.output
            && *out != got.stdout
        {
            problems.push_str(&format!(
                "  stdout differs (- expected, + actual):\n{}",
                diff(out, &got.stdout)
            ));
        }
        if case.error.is_none() && got.code == 0 {
            let want = case.stderr.as_deref().unwrap_or_default();
            if want != got.stderr {
                problems.push_str(&format!(
                    "  stderr differs (- expected, + actual):\n{}",
                    diff(want, &got.stderr)
                ));
            }
        }
        if let Some(err) = &case.error
            && *err != got.stderr
        {
            problems.push_str(&format!(
                "  stderr differs (- expected, + actual):\n{}",
                diff(err, &got.stderr)
            ));
        }
        if !problems.is_empty() {
            failures.push(format!("{name}:\n{problems}"));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn input_from_file() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    fs::write(dir.join("in.txt"), "ab\r\ncd\r\n").unwrap();
    fs::write(
        dir.join("s.fox"),
        "$$.dbg\n\"\\r\".dbg\n$$.lines.map(.len).print",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fox"))
        .args(["s.fox", "in.txt"])
        .current_dir(&dir)
        .output()
        .expect("run fox");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "[2, 2]");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "[line 1] \"ab\\ncd\\n\"\n[line 2] \"\\r\"\n"
    );
}

/// `fox check` parses only: syntax errors render like a run's, a runtime-only error passes.
#[test]
fn check_subcommand() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    fs::write(dir.join("bad.fox"), "x = (1 +\ny = 2\n").unwrap();
    fs::write(dir.join("fine.fox"), "print(nope)\n").unwrap();
    let check = |file: &str| {
        Command::new(env!("CARGO_BIN_EXE_fox"))
            .args(["check", file])
            .current_dir(&dir)
            .output()
            .expect("run fox check")
    };
    let run = Command::new(env!("CARGO_BIN_EXE_fox"))
        .arg("bad.fox")
        .current_dir(&dir)
        .output()
        .expect("run fox");

    let bad = check("bad.fox");
    assert_eq!(bad.status.code(), Some(1));
    assert!(bad.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&bad.stderr).replace("\r\n", "\n");
    assert_eq!(
        stderr,
        String::from_utf8_lossy(&run.stderr).replace("\r\n", "\n")
    );
    assert!(stderr.contains(" --> bad.fox:"), "{stderr}");

    let fine = check("fine.fox");
    assert_eq!(fine.status.code(), Some(0));
    assert!(fine.stdout.is_empty() && fine.stderr.is_empty());
}

/// `fox expect`: exit 0 for Passed and Partial (output missing lines), 1 for Failed (mismatch,
/// extra output or runtime error).
#[test]
fn expect_subcommand() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    fs::write(dir.join("e.fox"), "1.print\n2.print\n").unwrap();
    fs::write(dir.join("boom.fox"), "1.print\n(1/0).print\n").unwrap();
    fs::write(dir.join("chk.fox"), "1.print\n? 1 == 1\n? 2 == 3\n").unwrap();
    fs::write(
        dir.join("chk_err.fox"),
        "1.print\n? 1 == 1\n? 1 / 0\n? 2 == 2\n",
    )
    .unwrap();
    fs::write(dir.join("chk_ok.fox"), "1.print\n? 1 == 1\n").unwrap();
    fs::write(dir.join("e_in.txt"), "").unwrap();
    for (name, expected) in [
        ("e_pass", "1\r\n2\r\n"),
        ("e_part", "1\n"),
        ("e_more", "1\n2\n3\n"),
        ("e_bad", "1\n3\n"),
    ] {
        fs::write(dir.join(name), expected).unwrap();
    }
    let expect = |script: &str, expected: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_fox"))
            .args(["expect", script, "e_in.txt", expected])
            .current_dir(&dir)
            .output()
            .expect("run fox expect");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        )
    };
    let result = "── result ──\n";
    assert_eq!(
        expect("e.fox", "e_pass"),
        (Some(0), format!("{result}✓ 1  1\n✓ 2  2\n── Passed ──\n"))
    );
    assert_eq!(
        expect("e.fox", "e_more"),
        (
            Some(0),
            format!("{result}✓ 1  1\n✓ 2  2\n… 3  3\n── Partial ──\n")
        )
    );
    assert_eq!(
        expect("e.fox", "e_bad"),
        (
            Some(1),
            format!("{result}✓ 1  1\n✗ 2  expected 3\n     got      2\n── Failed ──\n")
        )
    );
    assert_eq!(
        expect("e.fox", "e_part"),
        (
            Some(1),
            format!("{result}✓ 1  1\n✗ 2  unexpected 2\n── Failed ──\n")
        )
    );
    assert_eq!(
        expect("boom.fox", "e_more"),
        (
            Some(1),
            format!("{result}✓ 1  1\n… 2  2\n… 3  3\n── Failed ──\n")
        )
    );
    // Check counts ride on the status rule; a failed check fails the run.
    assert_eq!(
        expect("chk_ok.fox", "e_part"),
        (Some(0), format!("{result}✓ 1  1\n── Passed · 1 check ──\n"))
    );
    assert_eq!(
        expect("chk.fox", "e_part"),
        (
            Some(1),
            format!("{result}✓ 1  1\n── Failed · 1/2 checks failed ──\n")
        )
    );
    // A check whose expression errors counts as failed; later checks never run.
    assert_eq!(
        expect("chk_err.fox", "e_part"),
        (
            Some(1),
            format!("{result}✓ 1  1\n── Failed · 1/2 checks failed ──\n")
        )
    );
}
