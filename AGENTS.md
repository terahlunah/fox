# Working on Fox

Fox is a minimalist, code-golf-friendly interpreted language for Advent of Code, written in Rust. A script reads one input (given by the interpreter) and prints output.

## Principles

1. **Simple, YAGNI.** When in doubt, pick the simpler design. Build only what a current test or example needs; iterate later.
2. **Concise and composable.** Every feature earns its place by shortening real AoC solutions. One obvious way to do a thing.
3. **Tests: high value, low weight.** Exhaustive unit tests are fine for small, finite domains (tokens, operators). Feature tests are not append-only: when adding one, check whether it replaces, merges with or makes another redundant, and delete redundant tests.
4. **Handover-ready.** A newcomer must be able to continue with no prior context. Docs are few, short and always current; a change that invalidates a doc updates it in the same commit.

## Roles

- The language is co-designed with the maintainer. Agents propose and challenge, flag cost and complexity, and never add language features or builtins unilaterally.
- Implementation of an agreed plan may be delegated to subagents, in separate worktrees when tasks run in parallel.

## Architecture

- Single crate, one module per stage. No workspace split until needed.
- Pipeline: source → lex → parse → resolve → compile to Rust closures → run. Details in `docs/internals.md`.
- Hand-written lexer and Pratt parser.
- Error messages are a feature: every error carries a source span and states what, where and why, with a hint when possible (format in `docs/spec.md` § Errors). Each error kind has a golden test of its full rendered message.
- Windows first; nothing non-portable.

## Testing

- **Unit tests**: inline `#[cfg(test)]`, for lexer, parser and builtin internals.
- **Feature tests**: golden files in `tests/cases/*.fox`, with input and expected output (or error, or `dbg` stderr) in comment blocks. One runner, `tests/cases.rs`. `just bless` regenerates expectations; review them with `git diff`.

## Workflow

- Language changes: `docs/spec.md` first, then tests, then implementation.
- One feature = spec delta + tests + implementation, in one commit.
- Recipes live in the `justfile`. Gate for every change: `just fmt`, `just lint` (clippy with `-D warnings`), `just test`.
- No dependency without a stated reason (in `Cargo.toml` and the README).

## Docs

Keep this set minimal:

| File | Content |
|---|---|
| `AGENTS.md` | How we work (this file). |
| `README.md` | What Fox is; install, usage, development. |
| `docs/spec.md` | Language reference and source of truth, with a short *Why* for non-obvious decisions. |
| `docs/internals.md` | Interpreter architecture, one page at most. |
| `editors/vscode/README.md` | Editor extension: install and features. |
| `site/` | Website: tour, recipes and searchable reference. |

Generated content, never edited by hand:

- **Builtin docs** (`sig`, `doc`, `example`) live in the registry in `src/builtins`. **Keyword, operator and syntax notes** (`kind`, `token`, `doc`, `example`) are the `NOTES` table in `src/builtins/docs.rs`; they appear in `fox-docs.json` and on the site, not in the spec.
- `just docs` generates from them: the spec's Builtins section, `editors/vscode/fox-docs.json`, the static list in `site/reference.html`, and `site/llms.txt` / `site/llms-full.txt` (llmstxt.org format, for agents).
- `just bless` embeds the golden snippets as static HTML: `site/tour/*.fox` into `index.html`, `site/recipes/*.fox` into `recipes.html` (a recipe's title and description are its leading `#` lines; recipes are also listed in `llms-full.txt`).
- Tests fail when any of these is stale, including the extension grammar's builtin list.

Site rule: every page reads fully without JavaScript (crawlers, LLMs). Scripts only add highlighting, tabs and search.
