//! The interpreter as a WebAssembly module, for the website's playground (`site/playground.html`).
//! It is the library target and mounts the interpreter modules itself, so the native build (where
//! this crate is empty) keeps them private to `main.rs`.
//!
//! The ABI is plain exports, without bindings: the page calls `alloc` twice and writes the script
//! and the input as UTF-8, calls `run`, then reads `output_ptr`/`output_len` and the check counts.
//! It instantiates the module afresh for every run, so nothing here is ever freed or reset.
#![cfg(target_arch = "wasm32")]
// The CLI-only parts of the mounted modules (docs generation, color detection) are unused here.
#![allow(dead_code)]

mod ast;
mod builtins;
mod compile;
mod diag;
mod eval;
mod lexer;
mod ops;
mod parser;
mod resolve;
mod value;

use std::{
    cell::{Cell, RefCell},
    io::Write,
};

thread_local! {
    /// The script's stdout, `dbg` output and diagnostics, interleaved in the order written.
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static CHECKS: Cell<eval::Checks> = Cell::new(eval::Checks::default());
}

struct Sink;

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        OUTPUT.with_borrow_mut(|o| o.extend_from_slice(buf));
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A buffer of `len` bytes for the page to write into.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    Box::leak(vec![0u8; len].into_boxed_slice()).as_mut_ptr()
}

/// Runs the script on the input (both written by the page into `alloc`ed buffers); returns the
/// exit code.
///
/// # Safety
/// Each pointer must come from `alloc` with at least the given length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn run(
    src: *const u8,
    src_len: usize,
    input: *const u8,
    input_len: usize,
) -> u32 {
    // SAFETY: the page writes into buffers from `alloc`, of these lengths.
    let text = |p, len| unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(p, len)) };
    // Like the CLI: a stray `\r` from pasted Windows text would end up in `lines` and `grid`.
    let src = text(src, src_len).replace("\r\n", "\n");
    let input = text(input, input_len).replace("\r\n", "\n");
    let (code, checks) = eval::run_source(
        "playground.fox",
        &src,
        input,
        Box::new(Sink),
        Box::new(Sink),
        false,
    );
    CHECKS.set(checks);
    code.into()
}

#[unsafe(no_mangle)]
pub extern "C" fn output_ptr() -> *const u8 {
    OUTPUT.with_borrow(|o| o.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn output_len() -> usize {
    OUTPUT.with_borrow(Vec::len)
}

#[unsafe(no_mangle)]
pub extern "C" fn checks_run() -> u32 {
    CHECKS.get().run
}

#[unsafe(no_mangle)]
pub extern "C" fn checks_failed() -> u32 {
    CHECKS.get().failed
}
