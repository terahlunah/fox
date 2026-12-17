<p align="center"><img src="site/assets/logo-dark.svg" alt="Fox" width="360"></p>

# Fox

A small, dynamically typed, interpreted language for solving programming puzzles such as Advent of Code.
A script reads one input string (bound to `$$`) and prints results; there is no other I/O.

```
s = $$.paras.map(.nums.sum).sort.rev
s[0].print
s.take(3).sum.print
```

**Website:** <https://terahlunah.github.io/fox/>: language tour, recipes, searchable reference and a playground that runs Fox in the browser.

## Documentation

| | |
|---|---|
| [`docs/spec.md`](docs/spec.md) | Language reference (source of truth). |
| [`docs/internals.md`](docs/internals.md) | Interpreter architecture. |
| [`editors/vscode/README.md`](editors/vscode/README.md) | VS Code extension. |
| [`AGENTS.md`](AGENTS.md) | Contribution conventions. |

## Install

Requires Rust 1.95 or later.

```
cargo install --git https://github.com/terahlunah/fox   # without cloning
cargo install --path .                                  # from a clone (or `just install`)
```

## Usage

| Command | Effect |
|---|---|
| `fox script.fox input.txt` | Run the script with the file's content as `$$`. |
| `fox script.fox -` | Read the input from stdin. Without an input argument, `$$` is empty. |
| `fox check script.fox` | Report syntax errors without running. |
| `fox fmt script.fox` | Normalize indentation and spacing in place; never reflows code. `fox fmt -` formats stdin to stdout. |
| `fox watch script.fox [input.txt]` | Re-run whenever the script or input changes. Ctrl+C quits. |
| `fox expect [-w] script.fox input.txt expected.txt` | Compare the output to an expected answer: Passed, Partial (later lines not output yet) or Failed (exit 1). `-w` re-runs on changes. |
| `fox builtins --json` | Print the builtin docs used by the editor extension. |
| `fox -v` | Print the version. |

Errors go to stderr with exit code 1; output printed before the error is kept. Exact behavior of each command is in the spec's Running section.

## Development

The repository pins nightly (`rust-toolchain.toml`) because formatting uses nightly rustfmt options; the code itself builds on stable. Common tasks are [`just`](https://github.com/casey/just) recipes:

| Recipe | Effect |
|---|---|
| `just test` | Unit tests and golden cases. |
| `just lint` | Clippy (`-D warnings`), format and `Cargo.toml` order checks. |
| `just fmt` | Format code and sort `Cargo.toml`. |
| `just bless` | Rewrite golden expectations and the snippets embedded in the site; review with `git diff`. |
| `just docs` | Regenerate the builtin docs (spec section, `fox-docs.json`, site reference list, `llms*.txt`). |
| `just wasm` | Build the interpreter as WebAssembly for the playground (`site/fox.wasm`). |
| `just site` | Regenerate the docs, build the playground's interpreter and serve the site at `http://localhost:8000` (needs Python 3). |
| `just bench` | Time the workloads in `bench/*.fox` (needs Python 3). |

### Golden tests

Feature tests are golden files in `tests/cases/*.fox`: the script, then comment blocks with the expected result.

```
x = 6 * 7
x.print
#== output
# 42
```

| Block | Content |
|---|---|
| `#== input` | Optional; fed on stdin. Without it `$$` is empty. |
| `#== output` | Expected stdout. |
| `#== error` | Expected stderr; the process must exit with code 1. |
| `#== stderr` | Expected stderr of a successful run (`dbg`). Any other stderr on success fails the case. |

Lines in a block start with `# ` (or `#` when empty). The tour (`site/tour/*.fox`) and recipes (`site/recipes/*.fox`) are golden files too.

### Benchmarks

`just bench` builds with the `profiling` profile (release with symbols) and prints the best and median time per script. Options: `--save` records a baseline that later runs compare against, a name filter (`just bench dicts`) runs a subset, `--runs n` sets the repetitions. For hotspots, profile `target/profiling/fox` (`fox.exe` on Windows) with a sampling profiler such as [samply](https://github.com/mstange/samply) (on Windows it needs admin and the Windows Performance Toolkit).

### Website

`site/` is plain HTML, CSS and JS: dark theme, no build step, no external requests. `just site` copies the generated `fox-docs.json` and the playground's `fox.wasm` (`just wasm`, needs `rustup target add wasm32-unknown-unknown`) into `site/` (both git-ignored). `.github/workflows/pages.yml` builds both and deploys the site to GitHub Pages.

The playground (`playground.html`) runs scripts in a Web Worker (`worker.js`) that instantiates `fox.wasm` afresh for each run; editing during a run terminates the worker, which is how a script that never ends is stopped. The script and input are kept in `localStorage`; Share copies a `playground.html#z=...` link (the script and input as deflated JSON in base64url); the page also reads `#code=...&input=...` (plain URL-encoded text, for links written by hand), imports either once and then drops it from the address bar. Browsers limit the call stack, so Fox recursion stops at about a thousand nested calls there.

## Dependencies

| Crate | Reason |
|---|---|
| `ctrlc` | Portable Ctrl+C handling, so `fox watch` exits 0 (CLI only). |
| `indexmap` | Insertion-ordered maps and sets, as dicts and sets are specified. |
| `mimalloc` | Global allocator (CLI only); the Windows system heap took 30–45% of run time on allocation-heavy scripts. |
| `num-bigint`, `num-integer`, `num-traits` | Big integers: correct division, gcd and modular exponentiation are too costly to hand-roll. |
