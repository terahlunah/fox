# Interpreter internals

Pipeline: `lexer.rs` (source to tokens) -> `parser.rs` (tokens to `ast.rs`) -> `eval.rs` (tree walk).
`diag.rs` renders every error; `main.rs` wires it together and runs the interpreter on a
thread with a 4 GiB (reserved, not committed) stack, since each Fox call nests several Rust frames.
Fox calls deeper than 100 000 give a "recursion too deep" error instead of a crash.

## Front end

- The lexer keeps newlines as tokens (collapsed). Strings carry their `{expr}` interpolations as
  pre-lexed token lists; strings and interpolations end at the line.
- The parser is Pratt: binding levels are constants at the top of `parser.rs`. Inside `()`/`[]`
  it skips newline tokens (`nl_depth`); a `{}` block resets that. A newline before a line that
  starts with `.` is skipped in the postfix loop. Method calls (`a.f(b)`, `a.f`, `a.{...}`) are
  desugared to plain `Call`s, so the evaluator has no member access.
- Lambdas: `{` first tries a header (patterns, commas, `:`) and rewinds if it is not one.
  Headerless and leading-dot lambdas (postfix chain plus at most one operator, via `binary`) push a frame that records the highest `$n` used. Every
  lambda also records the names its body mentions (`LambdaDef::uses`), which is the capture list.
- Errors: one per statement; `sync` skips to the next statement boundary, balancing brackets.
- `fmt.rs` (`fox fmt`) reuses the lexer's token spans (so brackets inside strings are invisible), requires a clean parse, and rewrites only line indentation and inter-token gaps from the source text.

## Values (`value.rs`)

`Value` is a 16-byte enum. Ints, big integers and floats are separate variants (one `num` type to users). `Big` (`Rc<BigInt>`) holds only integers outside i64: `Value::big` demotes to `Int` whenever the value fits, so `Eq`/`Hash` need no Int-vs-Big case. The i64 arithmetic in `ops.rs` is the fast path; an overflowing result is recomputed exactly in `big_arith`.
Strings, lists, dicts (`IndexMap` + optional default), sets (`IndexSet`) and ranges are behind `Rc`
and mutated with `Rc::make_mut`: assignment is a refcount bump and the first write to a shared
value copies it. Assignment targets are therefore moved out of their slot before in-place updates
(`x |= [..]` extends without copying). Hashing uses FxHash (`value::FxHasher`): scripts are trusted, so SipHash's flooding resistance buys nothing. `Eq`/`Hash` are structural; `1 == 1.0` (also for floats beyond i64 against `Big`) and equal hashes,
and dicts/sets compare and hash independent of order. Ranges are `(start, end?, inclusive, step)`
with O(1) `len`, `in`, indexing and `rev` (a negative step).

`ops.rs` holds operators and indexing. They return span-less errors (`OpErr`, `IndexErr`) that
`eval.rs` turns into diagnostics with labels.

## Scoping (`eval.rs`)

The parser interns every identifier into a `Name { id, text }` (`ast::Interner`), seeded with the builtin names in registry order, so ids below the builtin count index `Interp::builtins`. `Program::names` maps ids back to text for error messages.

A function call runs in a `Frame`: one flat `Vec<(id, Value)>` with blocks as marks into it.
Lookup is frame (innermost first), then `Interp::globals` (a `Vec<Option<Value>>` indexed by id), then builtins. Assignment rebinds a
name found in the frame, else creates it in the current block. The script's outermost block is
the global table itself, so top-level names are resolved at call time (recursion, later
definitions). Inside a function a global is never written: assignment creates a frame local.

Creating a lambda copies the values of its `uses` that are currently frame locals into
`Closure::captured`; a call starts its frame with those. Names that are globals or builtins are
not captured.

`Func` is `User` (closure), `Builtin`, or `Memo`: the wrapped function plus a `RefCell` cache keyed by
the argument list, living in the shared `Rc<Func>`. `Interp::call` checks the cache, calls through,
and stores the result; the borrow is dropped around the call because the body re-enters the cache. A key (`MemoKey`) stores its hash, so table growth does not rehash long argument lists.

## Builtins (`builtins/`)

Each builtin is a `Builtin { name, params, arity, lift, sig, doc, example, f }` value (`sig`, `doc` and `example` are editor/spec documentation; `builtins/docs.rs` generates the JSON and the spec section from them, and a test runs every example), so `f(x)` and `x.f` are the same call.
Optional trailing parameters are marked `?` in `params` (`Builtin::required` counts the rest); `Interp::call` checks the argument count against that range and pads the missing ones with nil (`Ctx::argc` keeps the real count, to tell an omitted argument from an explicit nil). User lambdas record `LambdaDef::required` the same way, and `call_user` spreads a lone list argument over the parameters (only where the call would otherwise be an arity error).
`lift` is handled once in `Interp::call_builtin`: a list first argument maps the builtin over its elements (recursively), so builtin functions only see scalars there.
`Ctx` gives them the call site and argument expressions for error spans; callbacks into Fox
functions go through `Interp::call_cb`. Errors from calls carry a trace (`Diag::trace`), pushed
as the error unwinds through `call_user` and collapsed when rendered. `CallInfo::via` names the calling builtin: traces say `called by fold`, and a parameter pattern or arity mismatch on the callback gets a hint with the shape parsed from that builtin's `sig`.
`print` goes through `Interp::print`, which owns the stdout writer;
A failed `?` check prints its report at once (`diag::render_check`, not a `Diag`) (`Interp::set_report` gives it the script path and color) and bumps `Interp::checks`; `main.rs` turns that into exit code 1 and the footer count. `dbg` writes straight to stderr and finds its line number from the script text (`Interp::set_source`).
