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
};

use diag::Diag;

/// Deep Fox recursion nests many Rust frames per call; the main thread's stack is too small.
const STACK_SIZE: usize = 4 << 30;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "check") {
        return match args.get(1) {
            Some(script) if args.len() == 2 => check(script),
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
    let (Some(script), input_path) = (args.first().cloned(), args.get(1).cloned()) else {
        eprintln!("usage: fox script.fox [input.txt | -]");
        return ExitCode::from(2);
    };
    let worker = std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || run(&script, input_path.as_deref()))
        .expect("failed to start the interpreter thread");
    worker.join().unwrap_or(ExitCode::from(101))
}

fn read_script(script: &str) -> Result<String, ExitCode> {
    match std::fs::read_to_string(script) {
        Ok(s) => Ok(s.replace("\r\n", "\n")),
        Err(e) => {
            eprintln!("error: cannot read `{script}`: {e}");
            Err(ExitCode::from(2))
        }
    }
}

fn report(script: &str, src: &str, errs: &[Diag]) -> ExitCode {
    for e in errs {
        eprint!("{}", e.render(script, src));
    }
    ExitCode::from(1)
}

/// Lexes and parses only, so editors get diagnostics without running (or feeding) the script.
fn check(script: &str) -> ExitCode {
    let src = match read_script(script) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let (toks, lex_errs) = lexer::lex(&src);
    if !lex_errs.is_empty() {
        return report(script, &src, &lex_errs);
    }
    match parser::parse(&src, toks) {
        Ok(_) => ExitCode::SUCCESS,
        Err(errs) => report(script, &src, &errs),
    }
}

fn run(script: &str, input_path: Option<&str>) -> ExitCode {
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
            return ExitCode::from(2);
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
        Ok(()) => ExitCode::SUCCESS,
        Err(d) => {
            let _ = std::io::stdout().flush();
            report(script, &src, &[*d])
        }
    }
}
