mod ast;
mod builtins;
mod compile;
mod diag;
mod eval;
mod expect;
mod fmt;
mod lexer;
mod ops;
mod parser;
mod resolve;
mod value;

use std::{
    cell::RefCell,
    io::{IsTerminal, Read, Write},
    panic::AssertUnwindSafe,
    process::ExitCode,
    rc::Rc,
    time::{Duration, Instant, SystemTime},
};

/// The Windows system heap is several times slower on the small, short-lived allocations
/// values and frames make.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use diag::Diag;
use eval::Checks;

/// Deep Fox recursion nests many Rust frames per call; the main thread's stack is too small.
const STACK_SIZE: usize = 4 << 30;

/// How often `fox watch` stats the files.
const POLL: Duration = Duration::from_millis(200);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "check") {
        return match args.get(1) {
            Some(script) if args.len() == 2 => ExitCode::from(check(script)),
            _ => {
                eprintln!("usage: fox check script.fox");
                ExitCode::from(2)
            }
        };
    }
    if args.first().is_some_and(|a| a == "fmt") {
        return match args.get(1) {
            Some(script) if args.len() == 2 => ExitCode::from(fmt_cmd(script)),
            _ => {
                eprintln!("usage: fox fmt script.fox | fox fmt -");
                ExitCode::from(2)
            }
        };
    }
    if args.first().is_some_and(|a| a == "builtins") {
        return match args.get(1).map(String::as_str) {
            Some("--json") if args.len() == 2 => {
                print!("{}", builtins::docs::json());
                ExitCode::SUCCESS
            }
            _ => {
                eprintln!("usage: fox builtins --json");
                ExitCode::from(2)
            }
        };
    }
    if args.first().is_some_and(|a| a == "expect") {
        return match parse_expect_args(&args[1..]) {
            Ok((watch, files)) => {
                let files = files.map(str::to_string);
                on_big_stack(move || expect_cmd(watch, files.each_ref().map(String::as_str)))
            }
            Err(msg) => {
                eprintln!("error: {msg}\nusage: fox expect [-w] script.fox input.txt expected.txt");
                ExitCode::from(2)
            }
        };
    }
    if args.first().is_some_and(|a| a == "watch") {
        return match parse_watch_args(&args[1..]) {
            Ok((script, input)) => {
                let (script, input) = (script.to_string(), input.map(str::to_string));
                on_big_stack(move || watch(&script, input.as_deref()))
            }
            Err(msg) => {
                eprintln!("error: {msg}\nusage: fox watch script.fox [input.txt]");
                ExitCode::from(2)
            }
        };
    }
    let (Some(script), input_path) = (args.first().cloned(), args.get(1).cloned()) else {
        eprintln!("usage: fox script.fox [input.txt | -]");
        return ExitCode::from(2);
    };
    on_big_stack(move || ExitCode::from(run(&script, input_path.as_deref()).0))
}

/// Runs `f` on a thread with a large stack; the one place that sets it up, shared by `run` and `watch`.
fn on_big_stack(f: impl FnOnce() -> ExitCode + Send + 'static) -> ExitCode {
    let worker = std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(f)
        .expect("failed to start the interpreter thread");
    worker.join().unwrap_or(ExitCode::from(101))
}

/// `[script, input?]` for `fox watch`. Stdin cannot be re-read on each run, so `-` is rejected.
fn parse_watch_args(args: &[String]) -> Result<(&str, Option<&str>), String> {
    match args {
        [script] => Ok((script, None)),
        [_, input] if input == "-" => {
            Err("`fox watch` cannot read stdin (`-`): it re-runs on file changes".into())
        }
        [script, input] => Ok((script, Some(input))),
        _ => Err("expected a script and an optional input file".into()),
    }
}

/// Modification times of the watched files; `None` for a file that cannot be stat'ed (mid-save).
type Stamp = Vec<Option<SystemTime>>;

fn stamp(paths: &[&str]) -> Stamp {
    let mtime = |p: &&str| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    paths.iter().map(mtime).collect()
}

/// Runs the script, then re-runs it whenever the script or input changes.
fn watch(script: &str, input: Option<&str>) -> ExitCode {
    let paths: Vec<&str> = std::iter::once(script).chain(input).collect();
    let given = input.map_or(String::new(), |i| format!(" < {i}"));
    watch_loop(&paths, &format!("{script}{given}"), || {
        let (code, checks) =
            std::panic::catch_unwind(|| run(script, input)).unwrap_or((101, Checks::default()));
        let note = checks_note(checks, true);
        match code {
            0 => (format!("ok{note}"), "32"),
            code => (format!("exit {code}{note}"), "31"),
        }
    })
}

/// Calls `f` (which returns the status shown in the footer and its SGR color), then again whenever one of
/// `paths` changes. A change is acted on only once the stamp is unchanged across two polls:
/// editors write files in several steps.
fn watch_loop(
    paths: &[&str],
    label: &str,
    mut f: impl FnMut() -> (String, &'static str),
) -> ExitCode {
    const DIM: &str = "\x1b[2m";
    const RESET: &str = "\x1b[0m";
    // Ctrl+C is how watch is quit: exit 0 instead of the OS's interrupted status (which
    // terminals such as VS Code report as a failure). The handler is installed here only, so
    // plain runs keep the default behaviour. An error means one is already set: nothing to do.
    let _ = ctrlc::set_handler(|| {
        let mut out = std::io::stdout();
        let _ = out.write_all(RESET.as_bytes());
        let _ = out.flush();
        std::process::exit(0);
    });
    let started = Instant::now();
    let mut runs = 0u32;
    let mut run_once = || {
        runs += 1;
        let t = started.elapsed().as_secs();
        // No local clock in std, so the header shows time since watching began.
        println!(
            "\x1b[2J\x1b[H{DIM}── {label} · run {runs} · +{:02}:{:02}:{:02} ──{RESET}",
            t / 3600,
            t / 60 % 60,
            t % 60
        );
        let _ = std::io::stdout().flush();
        let t0 = Instant::now();
        let (status, code) = f();
        println!(
            "\x1b[{code}m── {status} · {:.0?} · watching, Ctrl+C to quit ──{RESET}",
            t0.elapsed()
        );
        let _ = std::io::stdout().flush();
    };
    // Stamp before running so an edit made during a run triggers another.
    let mut seen = stamp(paths);
    run_once();
    let mut pending: Option<Stamp> = None;
    loop {
        std::thread::sleep(POLL);
        let now = stamp(paths);
        if now == seen {
            pending = None;
        } else if pending.as_ref() == Some(&now) {
            seen = now;
            pending = None;
            run_once();
        } else {
            pending = Some(now);
        }
    }
}

/// `[-w] script input expected` for `fox expect`; returns whether to watch.
fn parse_expect_args(args: &[String]) -> Result<(bool, [&str; 3]), String> {
    let watch = args.iter().any(|a| a == "-w");
    let rest: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "-w")
        .collect();
    match rest[..] {
        [_, "-", _] if watch => {
            Err("`fox expect -w` cannot read stdin (`-`): it re-runs on file changes".into())
        }
        [script, input, expected] => Ok((watch, [script, input, expected])),
        _ => Err("expected a script, an input file and an expected-output file".into()),
    }
}

/// ` · N checks` (dim) or ` · F/N checks failed` (magenta, like the failure reports) for a status
/// line; empty when none ran. The status line is red whenever a check failed, so the color is
/// restored to red after the count.
fn checks_note(c: Checks, color: bool) -> String {
    if c.run == 0 {
        return String::new();
    }
    if c.failed > 0 {
        let note = format!(" · {}/{} checks failed", c.failed, c.run);
        return if color {
            format!("\x1b[{}m{note}\x1b[31m", diag::CHECK_COLOR)
        } else {
            note
        };
    }
    let s = if c.run == 1 { "" } else { "s" };
    let note = format!(" · {} check{s}", c.run);
    if color {
        format!("\x1b[2m{note}\x1b[22m")
    } else {
        note
    }
}

/// Runs the script once and prints the comparison with the expected file.
fn expect_once(script: &str, input: &str, expected: &str, color: bool) -> (expect::Status, Checks) {
    let Ok(expected) = std::fs::read_to_string(expected)
        .inspect_err(|e| eprintln!("error: cannot read `{expected}`: {e}"))
    else {
        return (expect::Status::Failed, Checks::default());
    };
    let captured = Rc::new(RefCell::new(Vec::new()));
    let sink = Capture(captured.clone());
    // A panic in one run must not end the watch.
    let (code, checks) = std::panic::catch_unwind(AssertUnwindSafe(|| {
        run_to(script, Some(input), Box::new(sink))
    }))
    .unwrap_or((101, Checks::default()));
    let actual = String::from_utf8_lossy(&captured.borrow()).into_owned();
    // A failed check makes the run's exit code 1, so the status is Failed like a runtime error.
    let (status, report) = expect::compare(&actual, &expected, code == 0, color);
    println!("{}", rule("result", None, color));
    print!("{report}");
    let _ = std::io::stdout().flush();
    (status, checks)
}

/// Collects the script's stdout; shared so it can be read once the interpreter is dropped.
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

/// `── title ──`, dim by default or in the given SGR color; plain when `color` is off.
fn rule(title: &str, code: Option<&str>, color: bool) -> String {
    let line = format!("── {title} ──");
    match (color, code) {
        (false, _) => line,
        (true, code) => format!("\x1b[{}m{line}\x1b[0m", code.unwrap_or("2")),
    }
}

fn expect_cmd(watch: bool, [script, input, expected]: [&str; 3]) -> ExitCode {
    let color = diag::use_color(std::io::stdout().is_terminal());
    if watch {
        return watch_loop(
            &[script, input, expected],
            &format!("expect {script} < {input}"),
            || {
                let (status, checks) = expect_once(script, input, expected, color);
                (
                    format!("{}{}", status.name(), checks_note(checks, true)),
                    status.code(),
                )
            },
        );
    }
    let (status, checks) = expect_once(script, input, expected, color);
    let title = format!("{}{}", status.name(), checks_note(checks, color));
    println!("{}", rule(&title, Some(status.code()), color));
    match status {
        expect::Status::Failed => ExitCode::FAILURE,
        _ => ExitCode::SUCCESS,
    }
}

fn read_script(script: &str) -> Result<String, u8> {
    match std::fs::read_to_string(script) {
        Ok(s) => Ok(s.replace("\r\n", "\n")),
        Err(e) => {
            eprintln!("error: cannot read `{script}`: {e}");
            Err(2)
        }
    }
}

fn report(script: &str, src: &str, errs: &[Diag]) -> u8 {
    let color = diag::use_color(std::io::stderr().is_terminal());
    for e in errs {
        eprint!("{}", e.render(script, src, color));
    }
    1
}

/// Lexes and parses only, so editors get diagnostics without running (or feeding) the script.
fn check(script: &str) -> u8 {
    let src = match read_script(script) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let (toks, lex_errs) = lexer::lex(&src);
    if !lex_errs.is_empty() {
        return report(script, &src, &lex_errs);
    }
    match parser::parse(&src, toks) {
        Ok(_) => 0,
        Err(errs) => report(script, &src, &errs),
    }
}

/// Formats `script` in place (written only when it changes), or stdin to stdout for `-`.
/// Unparseable source is left alone and its errors reported like `check`.
fn fmt_cmd(script: &str) -> u8 {
    let stdin = script == "-";
    let src = if stdin {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map(|_| s)
    } else {
        std::fs::read_to_string(script)
    };
    let src = match src {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read `{script}`: {e}");
            return 2;
        }
    };
    let out = match fmt::format(&src) {
        Ok(o) => o,
        Err(errs) => return report(script, &src.replace("\r\n", "\n"), &errs),
    };
    if stdin {
        let mut stdout = std::io::stdout();
        return match stdout
            .write_all(out.as_bytes())
            .and_then(|()| stdout.flush())
        {
            Ok(()) => 0,
            Err(_) => 2,
        };
    }
    if out != src
        && let Err(e) = std::fs::write(script, out)
    {
        eprintln!("error: cannot write `{script}`: {e}");
        return 2;
    }
    0
}

fn run(script: &str, input_path: Option<&str>) -> (u8, Checks) {
    run_to(
        script,
        input_path,
        Box::new(std::io::BufWriter::new(std::io::stdout())),
    )
}

/// A run with its stdout going to `out`; diagnostics always go to stderr. The exit code is 1
/// when a `?` check failed, even if the script otherwise completed.
fn run_to(script: &str, input_path: Option<&str>, out: Box<dyn Write>) -> (u8, Checks) {
    let none = Checks::default();
    let src = match read_script(script) {
        Ok(s) => s,
        Err(code) => return (code, none),
    };
    let input = match input_path {
        Some("-") => {
            let mut s = String::new();
            std::io::stdin().read_to_string(&mut s).map(|_| s)
        }
        Some(p) => std::fs::read_to_string(p),
        // Never read stdin implicitly: a script run without input must not hang on a terminal.
        None => Ok(String::new()),
    };
    let input = match input {
        // Inputs saved on Windows have CRLF line endings; a stray `\r` would end up in
        // `lines`, `chars` and `grid`.
        Ok(s) => s.replace("\r\n", "\n"),
        Err(e) => {
            eprintln!("error: cannot read the input: {e}");
            return (2, none);
        }
    };

    let (toks, lex_errs) = lexer::lex(&src);
    if !lex_errs.is_empty() {
        return (report(script, &src, &lex_errs), none);
    }
    let prog = match parser::parse(&src, toks) {
        Ok(p) => p,
        Err(errs) => return (report(script, &src, &errs), none),
    };
    let mut interp = eval::Interp::new(input, out);
    interp.set_source(&src);
    interp.set_report(script, diag::use_color(std::io::stderr().is_terminal()));
    let result = interp.run(&prog);
    interp.flush();
    let checks = interp.checks();
    let code = match result {
        Ok(()) => u8::from(checks.failed > 0),
        Err(d) => {
            let _ = std::io::stdout().flush();
            report(script, &src, &[*d])
        }
    };
    (code, checks)
}

#[cfg(test)]
mod tests {
    use super::{parse_expect_args, parse_watch_args};

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn watch_args() {
        assert_eq!(parse_watch_args(&args(&["a.fox"])), Ok(("a.fox", None)));
        assert_eq!(
            parse_watch_args(&args(&["a.fox", "i.txt"])),
            Ok(("a.fox", Some("i.txt")))
        );
        assert!(
            parse_watch_args(&args(&["a.fox", "-"]))
                .unwrap_err()
                .contains("stdin")
        );
        assert!(parse_watch_args(&args(&[])).is_err());
        assert!(parse_watch_args(&args(&["a", "b", "c"])).is_err());
    }

    #[test]
    fn expect_args() {
        assert_eq!(
            parse_expect_args(&args(&["a", "i", "e"])),
            Ok((false, ["a", "i", "e"]))
        );
        assert_eq!(
            parse_expect_args(&args(&["-w", "a", "i", "e"])),
            Ok((true, ["a", "i", "e"]))
        );
        assert_eq!(
            parse_expect_args(&args(&["a", "-", "e"])),
            Ok((false, ["a", "-", "e"]))
        );
        assert!(
            parse_expect_args(&args(&["-w", "a", "-", "e"]))
                .unwrap_err()
                .contains("stdin")
        );
        assert!(parse_expect_args(&args(&["a", "i"])).is_err());
    }
}
