# Interpreter internals

## Pipeline

| Stage | Module | Role |
|---|---|---|
| Lex | `lexer.rs` | Source to tokens. |
| Parse | `parser.rs` | Tokens to the tree in `ast.rs`. |
| Resolve | `resolve.rs` | Names to frame slots; runs at the end of `parser::parse`. |
| Compile | `compile.rs` | Tree to Rust closures: the script at run, each lambda on its first call (cached in `LambdaDef::code`). |
| Run | `eval.rs` | Runtime state: names, calls, diagnostics. |

`diag.rs` renders every error. `eval::run_source` wires the stages together for one script. `main.rs` is the CLI: it runs the interpreter on a thread with a 4 GiB stack (reserved, not committed), since each Fox call nests several Rust frames. Fox calls deeper than 100 000 give a "recursion too deep" error instead of a crash.

`wasm.rs` is the library target, built only for `wasm32-unknown-unknown` (the website's playground): it mounts the same modules as `main.rs` and exports `run` with a plain C ABI, writing stdout, `dbg` output and diagnostics to one buffer. `Interp` therefore takes its stderr as a writer too. There, the browser's call stack limit is hit long before 100 000 calls; the page reports the trap.

## Front end

- **Lexer.** Newlines are tokens (collapsed). Strings carry their `{expr}` interpolations as pre-lexed token lists; strings and interpolations end at the line.
- **Parser.** Pratt; binding levels are constants at the top of `parser.rs`. Inside `()`/`[]` newline tokens are skipped (`nl_depth`); a `{}` block resets that. A newline before a line starting with `.` is skipped in the postfix loop. Method calls (`a.f(b)`, `a.f`, `a.{...}`) are desugared to plain `Call`s, so the evaluator has no member access.
- **Lambdas.** `{` first tries a header (patterns, commas, `:`) and rewinds if there is none. Headerless and leading-dot lambdas (a postfix chain plus at most one operator, via `binary`) push a frame that records the highest `$n` used. Every lambda records the names its body mentions (`LambdaDef::uses`): its capture list.
- **Errors.** One per statement: `sync` skips to the next statement boundary, balancing brackets. Warnings (`Diag::warning`) come from one pass after parsing (`Parser::dropped`, unused values) and travel in `Program::warnings`; `run_source` prints them before running.
- **Formatter.** `fmt.rs` (`fox fmt`) reuses the lexer's token spans (so brackets inside strings are invisible), requires a clean parse, and rewrites only line indentation and the gaps between tokens.

## Values (`value.rs`, `ops.rs`)

- `Value` is a 24-byte enum. Ints, big integers and floats are separate variants of the one user-facing `num` type. `Big` (`Rc<BigInt>`) only holds integers outside i64: `Value::big` demotes to `Int` whenever the value fits, so `Eq`/`Hash` need no Int-vs-Big case. i64 arithmetic in `ops.rs` is the fast path; an overflowing result is recomputed exactly in `big_arith`.
- Strings, lists, dicts (`IndexMap` + optional default), sets (`IndexSet`) and ranges are behind `Rc` and mutated with `Rc::make_mut`: assignment is a refcount bump, and the first write to a shared value copies it. Assignment targets are therefore moved out of their slot before in-place updates (`x |= [..]` extends without copying).
- Hashing uses FxHash (`value::FxHasher`): scripts are trusted, so SipHash's flooding resistance buys nothing. `Eq`/`Hash` are structural: `1 == 1.0` with equal hashes (also for floats beyond i64 against `Big`), and dicts and sets compare and hash independently of order.
- Ranges are `(start, end?, inclusive, step)`, with O(1) `len`, `in`, indexing and `rev` (a negative step).
- **Points.** Lists of 2 or 3 integers that fit in i32 (grid points) are stored inline as `Point2`/`Point3`, without an `Rc<Vec>`. `Value::list` canonicalizes (like `Value::big`), and `Eq`/`Hash`/`compare` treat a point as the list of `Int`s it represents, so a point equals a heap list built by mutation. Read lists through `Value::as_list` (a `ListRef` that derefs to `[Value]`) and test with `is_list`; never match `Value::List` alone. Mutation goes through `make_list_mut`, which promotes a point to a heap list (it is not re-packed). `ops.rs` has i32 fast paths for element-wise `+ - *` on points.
- `ops.rs` holds operators and indexing. They return span-less errors (`OpErr`, `IndexErr`) that `eval.rs` turns into diagnostics with labels.

## Scoping (`resolve.rs`, `eval.rs`)

The parser interns every identifier into a `Name { id, text }` (`ast::Interner`), seeded with the builtin names in registry order, so ids below the builtin count index `Interp::builtins`. `Program::names` maps ids back to text for error messages.

`resolve.rs` annotates the tree in place; `compile.rs` lowers the annotated tree.

- Each function (a lambda, or the script) has one `Frame` of `Option<Value>` slots, `None` meaning unassigned. A slot that an anonymous lambda may share (`FrameInfo::shared`) can instead hold its variable in `Frame::cells` (see Capture).
- A scope (a lambda's root, a `for` pattern or `match` arm pattern, a `{...}` block) owns a contiguous slot range for the names it declares directly: assignment targets, index-target names, parameters, captured names, loop patterns. `Block::scope`, `For::scope` and `Arm::scope` are these ranges, cleared on every exit (including `break`, `continue`, `ret` and errors), so a re-entered block starts unassigned.
- The script's outermost level is not a scope: its names are `Interp::globals` (a `Vec<Option<Value>>` indexed by id), which is how functions see top-level names at call time. Only the script's top-level blocks get slots (`Program::frame`).

Scoping stays partly dynamic because a name may be assigned on some paths only. Every `Name`, pattern name and index target carries a `Var`: the slots of all scopes of its function that declare the name, innermost first. The rules, in `eval.rs`:

| Operation | Rule |
|---|---|
| Read | The first set slot of the `Var`, else the global, else the builtin, else an unknown-name error (candidates: the set slots, the globals and the builtins). |
| Assign | The first set slot; else the global (when the `Var` is empty or the global exists), in a function too; else the innermost slot (`Var[0]`). A cell is written through. |
| Declare (parameters, `for` patterns) | `Var[0]`, unconditionally, dropping its cell (a loop pattern does not share the previous iteration's). |
| `take_var` (compound assignment) | Moves the value out of the first set slot, else out of the global. Builtins are never taken. |
| `var_slot` (index assignment) | The first set slot, else the global, borrowed in place (`VarMut`). |

**Capture.** Creating a lambda fills `Closure::captured` from the creator's frame: each `LambdaDef::captures` entry pairs a callee root slot with the creator's `Var`. A parameter of the lambda is never captured, and globals never are (a lambda writes them directly). `uses` (every name the body or a nested lambda mentions) makes capture transitive: an outer lambda holds a name so that an inner one can capture it from it. A call allocates the callee's frame (`LambdaDef::frame`) and fills the captured slots.

- A **named** lambda (the direct right side of an assignment, or `memo`'s direct argument; `Resolver::value`) copies the first set source slot (an unassigned name is not captured, so the callee reads the global). `resolve.rs` rejects assigning such a copy, also from an anonymous lambda sharing it (`check_assign` walks out through the shared captures).
- An **anonymous** lambda shares (`Capture::shared`) a name that is assigned anywhere in the region of its owning named lambda (`Func::assigned`, precomputed per named lambda and for the script). `Frame::share` moves the creator's variable into a `Cell` (`Rc<RefCell<Option<Value>>>`, unassigned if it has no value yet) in `Frame::cells`, and the callee's frame holds the same cell; nested anonymous lambdas share it too. A shared name that is never assigned is copied, which cannot be told apart. The slots involved are marked in `FrameInfo::shared`; `compile.rs` gives every other `Var` the fast paths and the name helpers instantiated with `CELLS = false`, so plain variables never check for cells, and a function that shares nothing has no `cells` at all. Leaving a scope empties its slots and cells, so a re-entered block or the next loop iteration starts a new variable while escaped lambdas keep the old cell.

## Execution (`compile.rs`, `eval.rs`)

`compile.rs` turns the tree into `Code = Box<dyn Fn(&mut Interp, &mut Frame) -> R>`. It holds the only `match` over `ExprKind` and owns evaluation order and control flow: blocks and their scope clearing, loops, short-circuiting, the `@`/`@@`/`?` statement shapes. Each arm compiles its children; its closure runs them and calls one helper of `eval.rs`. `eval.rs` keeps `Interp`, `Frame`, the name rules above, calls and every diagnostic; its helpers take values and spans, never expressions, so each error is built in one place.

- Closures own the spans, `Name`s, `Var`s and `Rc<LambdaDef>`s they need and never refer to the tree. A `Lambda` node compiles to a capture of its `Rc`; the body is compiled on the first call, so recursion needs nothing special. Whether code belongs to the script (`main`) or to a lambda is known while compiling, which fixes the assignment rule.
- Control flow travels in the error channel of `R` as `Flow`: `Break` and `Continue` stop at the enclosing loop, `Ret` at the enclosing lambda call (`call_user`), `Err` carries a diagnostic. `Ret` boxes its value so that `R` stays the size of a `Value`.
- Builtin names cannot be bound (`resolve.rs` rejects any assignment, parameter or `for` pattern naming one), so an id below the builtin count is never a slot or a global. Reads of them still go through the generic lookup (one `Option` test on the global) rather than being resolved at compile time; specializing that was not worth a code path.

Specializations handle only the case that cannot fail and fall back to the shared helper, which alone builds diagnostics; the frame, global, builtin lookup order is always kept:

- Name reads by `Var` length (none, one slot, several).
- In a lambda, a one-slot assignment target whose slot holds a value writes that slot; the first assignment of a call (or a variable in a cell) goes through `assign_name`, which checks for a global.
- One closure per integer operator (`+ - *` and comparisons) with the `i64` case inline; a constant integer right operand skips its closure call. Overflow and every other operand type go to `ops::binary`.
- Conditions (`if`, `while`, `?:`, and `and`/`or`/`not` inside them) are `Cond` closures returning a `bool`; an integer comparison skips building a `Value::Bool`.

**Memoization.** `Func` is `User` (a closure), `Builtin`, or `Memo`: the wrapped function plus a `RefCell` cache keyed by the argument list, living in the shared `Rc<Func>`. `Interp::call` checks the cache, calls through and stores the result; the borrow is dropped around the call because the body re-enters the cache. A key (`MemoKey`) stores its hash, so table growth does not rehash long argument lists.

## Builtins (`builtins/`)

Each builtin is a `Builtin { name, params, arity, lift, sig, doc, example, f }` value, so `f(x)` and `x.f` are the same call.

- **Docs.** `sig`, `doc` and `example` document the builtin; `builtins/docs.rs` generates the JSON, the spec section, the site list and `llms*.txt` from them, and a test runs every example.
- **Arity.** Optional trailing parameters are marked `?` in `params` (`Builtin::required` counts the rest). `Interp::call` checks the argument count against that range and pads missing ones with nil (`Ctx::argc` keeps the real count, to tell an omitted argument from an explicit nil). User lambdas record `LambdaDef::required` the same way, and `call_user` spreads a lone list argument over the parameters where the call would otherwise be an arity error.
- **Lifting.** `lift` is handled once, in `Interp::call_builtin`: a list first argument maps the builtin over its elements (recursively), so builtin functions only see scalars there.
- **Callbacks and traces.** `Ctx` gives builtins the call site and argument spans for errors; callbacks into Fox functions go through `Interp::call_cb`. Errors carry a trace (`Diag::trace`), pushed as the error unwinds through `call_user` and collapsed when rendered. `CallInfo::via` names the calling builtin: traces say `called by fold`, and a parameter-pattern or arity mismatch on the callback gets a hint with the shape parsed from that builtin's `sig`.
- **Output.** `print` goes through `Interp::print`, which owns the stdout writer. `dbg` writes straight to stderr and finds its line number from the script text (`Interp::set_source`).
- **Checks.** A failed `?` check prints its report at once (`diag::render_check`, not a `Diag`; `Interp::set_report` provides the script path and color) and bumps `Interp::checks`; `main.rs` turns that into exit code 1 and the footer count.
