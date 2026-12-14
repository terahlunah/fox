mod ast;
mod builtins;
mod diag;
mod eval;
mod lexer;
mod ops;
mod parser;
mod value;

use std::{
    io::{Read, Write},
    process::ExitCode,
    time::{Duration, Instant, SystemTime},
};

use diag::Diag;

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
    on_big_stack(move || ExitCode::from(run(&script, input_path.as_deref())))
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
type Stamp = [Option<SystemTime>; 2];

fn stamp(script: &str, input: Option<&str>) -> Stamp {
    let mtime = |p: &str| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    [mtime(script), input.and_then(mtime)]
}

/// Runs the script, then re-runs it whenever the script or input changes. A change is acted on
/// only once the stamp is unchanged across two polls: editors write files in several steps.
fn watch(script: &str, input: Option<&str>) -> ExitCode {
    const DIM: &str = "\x1b[2m";
    const RESET: &str = "\x1b[0m";
    let started = Instant::now();
    let mut runs = 0u32;
    let mut run_once = || {
        runs += 1;
        let t = started.elapsed().as_secs();
        let given = input.map_or(String::new(), |i| format!(" < {i}"));
        // No local clock in std, so the header shows time since watching began.
        println!(
            "\x1b[2J\x1b[H{DIM}── {script}{given} · run {runs} · +{:02}:{:02}:{:02} ──{RESET}",
            t / 3600,
            t / 60 % 60,
            t % 60
        );
        let _ = std::io::stdout().flush();
        let t0 = Instant::now();
        // A panic in one run must not end the watch.
        let code = std::panic::catch_unwind(|| run(script, input)).unwrap_or(101);
        let status = if code == 0 {
            "ok".to_string()
        } else {
            format!("exit {code}")
        };
        println!(
            "{DIM}── {status} · {:.0?} · watching, Ctrl+C to quit ──{RESET}",
            t0.elapsed()
        );
        let _ = std::io::stdout().flush();
    };
    // Stamp before running so an edit made during a run triggers another.
    let mut seen = stamp(script, input);
    run_once();
    let mut pending: Option<Stamp> = None;
    loop {
        std::thread::sleep(POLL);
        let now = stamp(script, input);
        if now == seen {
            pending = None;
        } else if pending == Some(now) {
            seen = now;
            pending = None;
            run_once();
        } else {
            pending = Some(now);
        }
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
    for e in errs {
        eprint!("{}", e.render(script, src));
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

fn run(script: &str, input_path: Option<&str>) -> u8 {
    let src = match read_script(script) {
        Ok(s) => s,
        Err(code) => return code,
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
            return 2;
        }
    };

    let (toks, lex_errs) = lexer::lex(&src);
    if !lex_errs.is_empty() {
        return report(script, &src, &lex_errs);
    }
    let prog = match parser::parse(&src, toks) {
        Ok(p) => p,
        Err(errs) => return report(script, &src, &errs),
    };
    let out = std::io::BufWriter::new(std::io::stdout());
    let mut interp = eval::Interp::new(input, Box::new(out));
    interp.set_source(&src);
    let result = interp.run(&prog);
    interp.flush();
    match result {
        Ok(()) => 0,
        Err(d) => {
            let _ = std::io::stdout().flush();
            report(script, &src, &[*d])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_watch_args;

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
}
