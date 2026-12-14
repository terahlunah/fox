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

fn run(script: &str, input_path: Option<&str>) -> ExitCode {
    let src = match std::fs::read_to_string(script) {
        Ok(s) => s.replace("\r\n", "\n"),
        Err(e) => {
            eprintln!("error: cannot read `{script}`: {e}");
            return ExitCode::from(2);
        }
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
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read the input: {e}");
            return ExitCode::from(2);
        }
    };

    let report = |errs: &[Diag]| {
        for e in errs {
            eprint!("{}", e.render(script, &src));
        }
        ExitCode::from(1)
    };
    let (toks, lex_errs) = lexer::lex(&src);
    if !lex_errs.is_empty() {
        return report(&lex_errs);
    }
    let prog = match parser::parse(&src, toks) {
        Ok(p) => p,
        Err(errs) => return report(&errs),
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
            report(&[*d])
        }
    }
}
