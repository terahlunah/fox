# Interpreter internals

Pipeline: `lexer.rs` (source to tokens) -> `parser.rs` (tokens to `ast.rs`) -> `resolve.rs` (names to frame slots, run at the end of `parser::parse`) -> `compile.rs` (tree to Rust closures; the script at run, each lambda on its first call, cached in `LambdaDef::code`) -> `eval.rs` (runtime state: names, calls, diagnostics).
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

`Value` is a 24-byte enum (`Rc<str>` is a fat pointer). Ints, big integers and floats are separate variants (one `num` type to users). `Big` (`Rc<BigInt>`) holds only integers outside i64: `Value::big` demotes to `Int` whenever the value fits, so `Eq`/`Hash` need no Int-vs-Big case. The i64 arithmetic in `ops.rs` is the fast path; an overflowing result is recomputed exactly in `big_arith`.
Strings, lists, dicts (`IndexMap` + optional default), sets (`IndexSet`) and ranges are behind `Rc`
and mutated with `Rc::make_mut`: assignment is a refcount bump and the first write to a shared
value copies it. Assignment targets are therefore moved out of their slot before in-place updates
(`x |= [..]` extends without copying). Hashing uses FxHash (`value::FxHasher`): scripts are trusted, so SipHash's flooding resistance buys nothing. `Eq`/`Hash` are structural; `1 == 1.0` (also for floats beyond i64 against `Big`) and equal hashes,
and dicts/sets compare and hash independent of order. Ranges are `(start, end?, inclusive, step)`
with O(1) `len`, `in`, indexing and `rev` (a negative step).

Lists of 2 or 3 integers that fit in i32 (grid points) are stored inline as `Point2`/`Point3`, without an `Rc<Vec>`. `Value::list` canonicalizes (like `Value::big`), and `Eq`/`Hash`/`compare` treat a point as the list of `Int`s it represents, so a point equals a heap list built by mutation. Read lists through `Value::as_list` (a `ListRef` derefing to `[Value]`) and test with `is_list`, never match `Value::List` alone; mutation goes through `make_list_mut`, which promotes a point to a heap list (it is not re-packed). `ops.rs` adds i32 fast paths for element-wise `+ - *` on points.

`ops.rs` holds operators and indexing. They return span-less errors (`OpErr`, `IndexErr`) that
`eval.rs` turns into diagnostics with labels.

## Scoping (`resolve.rs`, `eval.rs`)

The parser interns every identifier into a `Name { id, text }` (`ast::Interner`), seeded with the builtin names in registry order, so ids below the builtin count index `Interp::builtins`. `Program::names` maps ids back to text for error messages.

`resolve.rs` annotates the tree in place; `compile.rs` lowers the annotated tree. Each function (a lambda, or the script) has one `Frame` of `Option<Value>` slots, `None` meaning unassigned. A scope (a lambda's root, a `for` pattern, a `{...}` block) owns a contiguous slot range for the names it declares directly (assignment targets, index-target names, parameters, captured names, loop patterns); `Block::scope` and `For::scope` are the ranges, cleared on every exit (including `break`, `continue` and errors) so a re-entered block starts unassigned. The script's outermost level is not a scope: its names are `Interp::globals` (a `Vec<Option<Value>>` indexed by id), which is how functions see top-level names at call time. Only the script's top-level blocks get slots (`Program::frame`).

Scoping stays partly dynamic because a name may be assigned on some paths only. Every `Name`, pattern name and index target carries a `Var`: the slots of all scopes of its function that declare the name, innermost first. The rules (`eval.rs`):

- Read: the first `Some` slot of the `Var`, else the global, else the builtin, else an unknown-name error (candidates are the `Some` slots, the globals and the builtins).
- Assign: the first `Some` slot; else at the top level the global (when the `Var` is empty or the global exists); else the innermost slot (`Var[0]`). Inside a function a global is never written.
- Declare (parameters, `for` patterns): `Var[0]` unconditionally.
- `take_var` (compound assignment) moves the value out of the first `Some` slot, else out of the global at the top level, else clones the global; builtins are never taken. `var_slot` (index assignment) is the same, but copies a global into `Var[0]` inside a function.

Creating a lambda copies values into `Closure::captured`: `LambdaDef::captures` pairs a callee root slot with the creator's `Var`, and the first `Some` source is copied (an unassigned name is not captured, so the callee reads the global). A name that is a parameter of the lambda is not captured. `uses` (every name the body or a nested lambda mentions) is what makes capture transitive: an outer lambda holds a name only so that an inner one can capture it from it. A call allocates the callee's frame (`LambdaDef::frame`) and fills the captured slots.

## Execution (`compile.rs`, `eval.rs`)

`compile.rs` turns the tree into `Code = Box<dyn Fn(&mut Interp, &mut Frame) -> R>`. It is the only `match` over `ExprKind` and owns evaluation order and control flow (blocks and their scope clearing, loops, short-circuiting, `@`/`@@`/`?` shapes). Each arm compiles its children, then its closure runs them and calls one helper of `eval.rs`. `eval.rs` keeps `Interp`, `Frame`, the name rules above, calls and every diagnostic; its helpers take values and spans, never expressions, so each error is built in one place.

Closures own the spans, `Name`s, `Var`s and `Rc<LambdaDef>`s they need and never refer to the tree. The script is compiled by `Interp::run`; a lambda body on its first call (`LambdaDef::code`), so compiling a `Lambda` node only captures its `Rc` and recursion needs nothing special. Whether code is the script's own (`main`) or a lambda's is known while compiling, which fixes the assignment rule.

Specializations handle only the case that cannot fail and fall into the shared helper, which alone builds diagnostics; the frame, global, builtin lookup order is always kept:

- Name reads by `Var` length (none, one slot, several).
- In a lambda, a one-slot assignment target always writes that slot.
- One closure per integer operator (`+ - *` and comparisons) with the `i64` case inline, and a constant integer right operand skips its closure call. Overflow and every other operand type go to `ops::binary`.
- Conditions (`if`, `while`, `?:`, `and`/`or`/`not` inside them) are `Cond` closures giving a `bool`; an integer comparison skips building a `Value::Bool`.

Builtins are never resolved at compile time: a later top-level assignment may shadow one, and the check is a single `Option` test. Borrowing a container for `xs[i]` and a Bool shortcut in `truth` measured within noise and were dropped.

Closure compilation replaced the tree walk: against it, the `loops` bench took 0.71x of the time, `calls` 0.66x, and a 20 s AoC workload 0.80x.

`Func` is `User` (closure), `Builtin`, or `Memo`: the wrapped function plus a `RefCell` cache keyed by
the argument list, living in the shared `Rc<Func>`. `Interp::call` checks the cache, calls through,
and stores the result; the borrow is dropped around the call because the body re-enters the cache. A key (`MemoKey`) stores its hash, so table growth does not rehash long argument lists.

## Builtins (`builtins/`)

Each builtin is a `Builtin { name, params, arity, lift, sig, doc, example, f }` value (`sig`, `doc` and `example` are editor/spec documentation; `builtins/docs.rs` generates the JSON and the spec section from them, and a test runs every example), so `f(x)` and `x.f` are the same call.
Optional trailing parameters are marked `?` in `params` (`Builtin::required` counts the rest); `Interp::call` checks the argument count against that range and pads the missing ones with nil (`Ctx::argc` keeps the real count, to tell an omitted argument from an explicit nil). User lambdas record `LambdaDef::required` the same way, and `call_user` spreads a lone list argument over the parameters (only where the call would otherwise be an arity error).
`lift` is handled once in `Interp::call_builtin`: a list first argument maps the builtin over its elements (recursively), so builtin functions only see scalars there.
`Ctx` gives them the call site and argument spans for errors; callbacks into Fox
functions go through `Interp::call_cb`. Errors from calls carry a trace (`Diag::trace`), pushed
as the error unwinds through `call_user` and collapsed when rendered. `CallInfo::via` names the calling builtin: traces say `called by fold`, and a parameter pattern or arity mismatch on the callback gets a hint with the shape parsed from that builtin's `sig`.
`print` goes through `Interp::print`, which owns the stdout writer;
A failed `?` check prints its report at once (`diag::render_check`, not a `Diag`) (`Interp::set_report` gives it the script path and color) and bumps `Interp::checks`; `main.rs` turns that into exit code 1 and the footer count. `dbg` writes straight to stderr and finds its line number from the script text (`Interp::set_source`).
