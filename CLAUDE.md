# Fox

Minimalist, code-golf-friendly interpreted language for Advent of Code, written in Rust. A script reads one input (given by the interpreter) and produces output. Status: slice 1: core language.

## Cornerstones

1. **Simple, YAGNI.** When in doubt, pick the simpler design. Build only what a current test or example needs. Iterate later if needed.
2. **Concise and composable.** Every feature earns its place by shortening real AoC solutions. One obvious way to do a thing.
3. **Tests: high value, low weight.** Exhaustive unit tests are fine for finite, small domains (tokens, operators). Feature-level tests are not append-only: when adding one, check whether it replaces, merges with, or makes another redundant. Delete redundant tests.
4. **Handover-ready.** A newcomer must be able to continue with no prior context. Docs are few, short, and always current. A change that invalidates a doc updates it in the same commit.

## Roles

- Language design is co-designed with the user. Claude proposes and challenges, flags cost/complexity, never adds language features or builtins unilaterally.
- Implementation of agreed plans may be delegated to subagents (worktrees when tasks are parallel).

## Architecture

- Single crate, modules per stage. No workspace split until needed.
- Pipeline: source → lex → parse → AST → evaluate (tree-walking interpreter).
- Hand-written lexer and recursive-descent (Pratt) parser.
- Error messages are a feature, not an afterthought: every error carries a source span, states what/where/why with a hint when possible (format in `docs/spec.md` § Errors). Each error kind has a golden test of its full rendered message.
- Platform: Windows first, nothing non-portable.

## Testing

- Unit tests: inline `#[cfg(test)]`, for lexer/parser/builtin internals.
- Feature tests: golden files in `tests/cases/*.fox`. Input and expected output (or error, or `dbg` stderr) live in comment blocks in the file. One runner (`tests/cases.rs`) runs and compares. `just bless` regenerates expectations; review via git diff.

## Workflow

- Language changes: `docs/spec.md` first, then tests, then implementation.
- One feature = spec delta + tests + implementation, one commit.
- Recipes in `justfile`. Gate per change: fmt, clippy (`-D warnings`), tests.
- No dependency without a stated reason.

## Docs (keep this set minimal)

- `CLAUDE.md`: how we work (this file).
- `README.md`: what Fox is, how to build/run/test.
- `docs/spec.md`: language reference, source of truth. Short inline "why" for non-obvious decisions.
- `docs/internals.md`: interpreter architecture, one page max.
- `editors/vscode/README.md`: editor extension install and tasks (its grammar's builtin list is checked by a test).
