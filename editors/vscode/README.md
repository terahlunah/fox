# Fox for VS Code

Language support for `.fox` files: syntax highlighting, completion, hover docs, signature help and syntax diagnostics. Plain JS, no build step and no npm dependencies.

Install: run **Developer: Install Extension from Location...** and pick this folder. It links the folder, so grammar edits apply after **Developer: Reload Window**. (Copying into `~/.vscode/extensions` is not picked up by recent VS Code.)

Highlighted: comments, keywords, `true false nil`, numbers (`0x`, `0b`, floats), strings with escapes and `{expr}` interpolation (highlighted as code), `$$` (the input), `$`/`$n` (lambda parameters), lambda headers (`{a, b:`), operators and builtin names. The builtin list in `syntaxes/fox.tmLanguage.json` is checked against the interpreter by a unit test (`cargo test`), so adding a builtin means adding it to the grammar's builtin regex too.

## Features

- **Completion**: builtins (signature, doc and example), keywords, and names assigned in the file. After a `.`, builtins come first.
- **Hover**: a builtin shows its signature, doc and example (`x.windows(2)`, `windows(x, 2)` and bare `windows` alike); keywords, operators and sigils (`??`, `..=`, `//`, `$$`, `$1`, `@[`, ...) show a short note; a variable shows where it was first assigned.
- **Signature help** on `(` and `,`, with the active parameter highlighted. For `x.f(`, the receiver counts as the first parameter.
- **Diagnostics**: `fox check` runs on open, save and (debounced) edit, on a temp copy of the buffer, so unsaved text is checked. It needs the `fox` binary: `just install` (or `cargo install --path <fox repo>`) puts it in `~/.cargo/bin`. Set `fox.path` if it is not on `PATH`; without a working binary, diagnostics are skipped and a status bar message says so.

The docs come from `fox-docs.json`, which is generated from the builtin registry in the interpreter (`fox builtins --json`). A unit test fails when it is stale: run `just docs` to regenerate it (and the builtin list in `docs/spec.md`). The pure helpers in `extension.js` (token detection, call scanning, diagnostic parsing) are exported so they can be exercised from plain node.

## Tasks

`.vscode/tasks.json` in this repo defines a run task (copy it to use it elsewhere). It needs the `fox` binary on `PATH` (see above). Without installing, replace `fox` in the command with `cargo run -q --manifest-path <fox repo>/Cargo.toml --`.

- **fox: run file** (the default build task, `Ctrl+Shift+B`) runs the open script on `input.txt` from the same folder.

It uses a problem matcher, so runtime errors show up in the Problems panel and as squiggles at the reported `file:line:col`. The matcher reads Fox's diagnostic format (an `error: <message>` line followed by ` --> <file>:<line>:<col>`) and expects the absolute path that `${file}` gives.

```json
{
  "version": "2.0.0",
  "tasks": [
    {
      "label": "fox: run file",
      "type": "shell",
      "command": "fox ${file} ${fileDirname}/input.txt",
      "group": { "kind": "build", "isDefault": true },
      "problemMatcher": {
        "owner": "fox",
        "source": "fox",
        "fileLocation": "absolute",
        "pattern": [
          { "regexp": "^(error|warning): (.*)$", "severity": 1, "message": 2 },
          { "regexp": "^\\s*--> (.*):(\\d+):(\\d+)$", "file": 1, "line": 2, "column": 3 }
        ]
      }
    }
  ]
}
```

## Using it outside this repo

1. Install the extension from this folder as above (it is global, not per workspace).
2. Put the `files.associations` entry in your user or workspace settings: `"files.associations": { "*.fox": "fox" }` (this repo's `.vscode/settings.json` has it).
3. Optionally copy `.vscode/tasks.json` into your puzzle repo's `.vscode/` folder. It expects `fox` on `PATH` and the puzzle input next to the script as `input.txt`; change the run command's second argument if yours is named differently.
