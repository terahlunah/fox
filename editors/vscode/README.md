# Fox for VS Code

Language support for `.fox` files: syntax highlighting, completion, hover docs, signature help and syntax diagnostics, plus a run button, input selection, watch and expect modes and an F5 debug type. Plain JS, no build step and no npm dependencies.

Install: run **Developer: Install Extension from Location...** and pick this folder. It links the folder, so grammar edits apply after **Developer: Reload Window**. (Copying into `~/.vscode/extensions` is not picked up by recent VS Code.)

Highlighted: comments, keywords, `true false nil`, numbers (`0x`, `0b`, floats), strings with escapes and `{expr}` interpolation (highlighted as code), `$$` (the input), `$`/`$n` (lambda parameters), lambda headers (`{a, b:`), operators and builtin names. The builtin list in `syntaxes/fox.tmLanguage.json` is checked against the interpreter by a unit test (`cargo test`), so adding a builtin means adding it to the grammar's builtin regex too.

## Features

- **Completion**: builtins (signature, doc and example), keywords, and names assigned in the file. After a `.`, builtins come first.
- **Hover**: a builtin shows its signature, doc and example (`x.windows(2)`, `windows(x, 2)` and bare `windows` alike); keywords, operators and sigils (`??`, `..=`, `//`, `$$`, `$1`, `&[`, ...) show a short note; a variable shows where it was first assigned.
- **Signature help** on `(` and `,`, with the active parameter highlighted. For `x.f(`, the receiver counts as the first parameter.
- **Diagnostics**: `fox check` runs on open, save and (debounced) edit, on a temp copy of the buffer, so unsaved text is checked. It needs the `fox` binary: `just install` (or `cargo install --path <fox repo>`) puts it in `~/.cargo/bin`. Set `fox.path` if it is not on `PATH`; without a working binary, diagnostics are skipped and a status bar message says so.
- **Formatting**: **Format Document** runs `fox fmt -` on the buffer (layout only: indentation and spacing, see the spec's Running section). Format on save is on by default for `.fox` files; turn it off with `"[fox]": { "editor.formatOnSave": false }` in your user settings. Files with syntax errors are left unchanged.

The docs come from `fox-docs.json`, which is generated from the builtin registry in the interpreter (`fox builtins --json`). Each builtin also carries `area` and `lifts` for the website; the extension ignores them. Keywords, operators and syntax forms are the `notes` (`kind`, `token`, `doc`, `example`) and drive the hover text; an operator note may list several tokens (`== !=`) that share it. A unit test fails when it is stale: run `just docs` to regenerate it (and the builtin list in `docs/spec.md`). The pure helpers in `extension.js` (token detection, call scanning, diagnostic parsing) are exported so they can be exercised from plain node.

## Running

All of this needs the `fox` binary (see Diagnostics; `fox.path` applies).

- **Run**: the play button in the editor title (or **Fox: Run File**, `Ctrl+Alt+R` / `Cmd+Alt+R`; F5 is the debugger) saves the file and runs it in the shared "Fox" terminal panel. It is a task with an argument array, so paths with spaces are quoted correctly for any shell. Runtime errors land in the Problems panel as errors and failed `?` checks as warnings (the `$fox` and `$fox-check` problem matchers).
- **Input**: remembered per script (workspace state). The first run uses the script folder's only `.txt` file; with several it asks (a pick list, `(no input)` or `Browse…`); with none it runs without input. The status bar shows the current input while a `.fox` file is active; click it, run **Fox: Select Input File**, or use **Run/Watch File With Input…** (play button dropdown) to change it.
- **Watch**: **Fox: Watch File** (the eye button next to play) opens a "Fox watch: <file>" terminal running `fox watch script input`, re-running on every save of the script or input. One watch at a time: watching another script replaces it, and changing the watched script's input (status bar item or **Fox: Select Input File**) restarts it with the new input.
- **Expect**: **Fox: Expect File** runs `fox expect script example expected` in the "Fox" panel; **Fox: Watch Expect File** runs it with `-w` in its own "Fox expect: <file>" terminal, which can run beside a plain watch. The example input and expected-output file are separate from the run input (typically `test.txt` against the real `input.txt`): the first use asks for both (pick lists of the folder's files, or `Browse…`) and remembers them per script. **Fox: Watch Expect File With Example…** (play button dropdown) asks again.
- **Run and Debug** (F5, no launch.json needed): the `fox` debug type runs the script and streams stdout and stderr to the Debug Console, errors keeping their multi-line format. Without a launch.json, F5 uses the active file and its input as above; the debug configuration picker also lists `<script> < <input.txt>` for every `.txt` beside the script, and `<script> (no input)`. There is no stepping or breakpoints. Launch attributes: `program` (default `${file}`) and `input` (optional; relative paths resolve from the script's folder).

## Using it outside this repo

1. Install the extension from this folder as above (it is global, not per workspace).
2. Put the `files.associations` entry in your user or workspace settings: `"files.associations": { "*.fox": "fox" }` (this repo's `.vscode/settings.json` has it).
