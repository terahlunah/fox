# Fox for VS Code

Syntax highlighting and bracket/comment/indent configuration for `.fox` files. No build step.

Install: run **Developer: Install Extension from Location...** and pick this folder. It links the folder, so grammar edits apply after **Developer: Reload Window**. (Copying into `~/.vscode/extensions` is not picked up by recent VS Code.)

Highlighted: comments, keywords, `true false nil`, numbers (`0x`, `0b`, floats), strings with escapes and `{expr}` interpolation (highlighted as code), `$$` (the input), `$`/`$n` (lambda parameters), lambda headers (`{a, b:`), operators and builtin names. The builtin list in `syntaxes/fox.tmLanguage.json` is checked against the interpreter by a unit test (`cargo test`), so adding a builtin means adding it to the grammar's builtin regex too.

## Tasks

`.vscode/tasks.json` in this repo defines two tasks (copy it to use them elsewhere). Both need the `fox` binary on `PATH`: `just install` (or `cargo install --path <fox repo>`) puts it in `~/.cargo/bin`. Without installing, replace `fox` in the commands with `cargo run -q --manifest-path <fox repo>/Cargo.toml --`.

- **fox: run file** (the default build task, `Ctrl+Shift+B`) runs the open script on `input.txt` from the same folder.
- **fox: check file** parses the open script without running it (`fox check`).

Both use a problem matcher, so errors show up in the Problems panel and as squiggles at the reported `file:line:col`. The matcher reads Fox's diagnostic format (an `error: <message>` line followed by ` --> <file>:<line>:<col>`) and expects the absolute path that `${file}` gives.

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
3. Copy `.vscode/tasks.json` into your puzzle repo's `.vscode/` folder. It expects `fox` on `PATH` and the puzzle input next to the script as `input.txt`; change the run command's second argument if yours is named differently.
