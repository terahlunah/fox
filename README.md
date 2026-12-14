# Fox

A small, dynamically typed, interpreted language for solving Advent of Code puzzles concisely.
A script reads one input string (bound to `$$`) and prints results; there is no other I/O.

```
s = $$.paras.map(.nums.sum).sort.rev
s[0].print
s.take(3).sum.print
```

The language reference is [`docs/spec.md`](docs/spec.md); the interpreter's structure is described in
[`docs/internals.md`](docs/internals.md). Working conventions are in [`CLAUDE.md`](CLAUDE.md).

## Build, run, test

Requires the nightly Rust toolchain (pinned by `rust-toolchain.toml`).

```
cargo build
cargo run -q -- script.fox input.txt     # input from a file
cargo run -q -- script.fox - < input.txt # or from stdin (`-`)
cargo test                               # unit tests and golden cases
```

`fox check script.fox` reports syntax errors without running the script. `fox watch script.fox [input.txt]` re-runs it (clearing the terminal) whenever the script or input file changes. Without an input argument `$$` is empty. Errors go to stderr with exit code 1; output printed before the error is kept. With
[`just`](https://github.com/casey/just): `just lint`, `just fmt`, `just test`, `just bless`.

## Editor support

`editors/vscode/` is a VS Code extension (highlighting, completion, hover docs, signature help, diagnostics, run button, watch, F5 debug-console runs; see its README). `fox builtins --json` prints the builtin docs the extension uses.

## Website

`site/` is a static showcase and searchable builtin reference (plain HTML/CSS/JS, dark theme only, no build step, no external requests). `just site` regenerates the docs, copies `editors/vscode/fox-docs.json` into `site/` (git-ignored) and serves it at `http://localhost:8000`. The language-tour snippets are `site/tour/*.fox` golden files, run by `cargo test`. `.github/workflows/pages.yml` deploys it to GitHub Pages; set `REPO_URL` in `site/app.js` to enable the GitHub links.

## Tests

Feature tests are golden files in `tests/cases/*.fox`: the script, then comment blocks with the
expected result.

```
x = 6 * 7
x.print
#== output
# 42
```

Blocks are `#== input` (optional, fed on stdin via `-`; without it `$$` is empty), and `#== output` and/or `#== error` (the exact
stderr text; the process must exit with code 1). A run that succeeds but writes to stderr (`dbg`) records it in `#== stderr`; any other
stderr output on success fails the case. Lines in a block start with `# ` (or `#` when
empty). `just bless` (`FOX_BLESS=1 cargo test --test cases`) rewrites the output/error blocks
after a deliberate change; review the result with `git diff`.

## Dependencies

- `indexmap`: insertion-ordered hash map and set, which dicts and sets are specified to be.
- `num-bigint` (with `num-integer`, `num-traits`): big integers; correct division, gcd and modular exponentiation are too costly to hand-roll.
