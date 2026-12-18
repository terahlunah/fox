# Fox language reference

Fox is a small, dynamically typed, interpreted language for solving programming problems. A script reads one input string and prints results with `print`.

```
s = $$.paras.map(.nums.sum).sort.rev
s[0].print
s.take(3).sum.print
```

## Running

| Command | Effect |
|---|---|
| `fox script.fox input.txt` | Run with the file's content bound to `$$`. |
| `fox script.fox -` | Read the input from stdin. |
| `fox check script.fox` | Report syntax errors only. |
| `fox fmt script.fox` / `fox fmt -` | Normalize layout in place / from stdin to stdout. |
| `fox watch script.fox [input.txt]` | Re-run on every change. |
| `fox expect [-w] script.fox input.txt expected.txt` | Compare the output to an expected answer. |
| `fox -v` / `fox --version` | Print the version (`fox 1.0.0`). |

### Run

The input has CRLF line endings normalized to LF. A leading UTF-8 byte order mark is ignored in the script, the input and the expected file. *Why: Windows editors and PowerShell may write one.* With no input argument `$$` is `""`: stdin is never read implicitly. Scripts have no file or I/O access: input in, output out.

### Check

`fox check` only lexes and parses. Syntax errors are printed like a run's (`--> script.fox:line:col`, the path as given), with exit code 1; warnings are printed the same way but exit 0, and a clean file prints nothing and exits 0. Runtime errors are not detected. *Why: editor integration without running the script.*

### Format

`fox fmt script.fox` rewrites the file in place (nothing is written when it is already formatted; prints nothing, exit 0). `fox fmt -` formats stdin to stdout, for editors. Source that does not parse is left unchanged: its syntax errors are printed like `fox check`'s, exit 1. Formatting is idempotent and changes layout only:

- Indentation is 4 spaces per level of open `( [ {`. A line indents one level past the line that opened its innermost bracket; a line starting with closers aligns with the line that opened them; a line starting with `.`, or following a trailing binary operator, `?` or ternary `:`, gets one more level.
- Runs of spaces between tokens collapse to one, spaces around a member-call `.` are removed (`xs .flat. map(. len)` becomes `xs.flat.map(.len)`), trailing whitespace is removed, at most one blank line is kept in a row, and the file ends with one newline. The file's line ending style (LF or CRLF) is kept.
- Spaces around other operators, line breaks, strings and comment text are never touched, and the gap before a trailing `#` comment is kept (alignment).

*Why: layout only, so golfed code keeps its shape.*

### Watch

`fox watch` clears the terminal and runs the script, then re-runs it whenever the script or input file changes (polled; a change must be stable across one poll). Each run is in-process with fresh state, and errors do not stop watching. `-` (stdin) is rejected. Ctrl+C quits with exit code 0.

When the script ran any `?` checks, the footer ends its status with ` · N checks` (dim), or ` · F/N checks failed` (magenta, like the check reports) when some failed. A check whose expression raises a runtime error counts as failed; later checks never run and are not counted. No count is shown when no check ran. `fox expect` shows the same note on its status rule. A plain run prints no summary: failed checks only show their reports and exit code 1.

### Expect

`fox expect` runs the script on the input and compares its stdout to `expected.txt`. *Why: AoC gives the example's answer before the real one, and part 1's before part 2's.*

Both texts are normalized (CRLF to LF, trailing whitespace at the end of the whole text trimmed), then compared line by line, by position. stderr (`dbg` lines, a runtime error's diagnostic) comes first, as in a normal run. Then comes a `── result ──` rule and one numbered line (1-based) per output or expected line:

| Line | Meaning |
|---|---|
| `✓ n  line` | Match. |
| `✗ n  expected X`, then an aligned `got` line | Mismatch. |
| `… n  X` | Expected line the output has not reached yet. |
| `✗ n  unexpected X` | Output beyond the expected lines. |

The last line is a rule with the status (with `-w`, the watch footer carries it instead):

- `Passed`: every expected line matches and the line counts are equal.
- `Partial`: every output line matches but there are fewer than expected (e.g. part 2 not implemented yet). No output at all against a non-empty expected file is Failed: nothing matched.
- `Failed`: any mismatch, any extra output line, no output against a non-empty expected file, a runtime or syntax error (the lines printed before it are still compared), a failed `?` check, or unreadable files.

Exit code is 0 for Passed and Partial, 1 for Failed, 2 for usage errors. Colors (ANSI) are used only when stdout is a terminal and `NO_COLOR` is unset: green, yellow and red for Passed, Partial and Failed. With `-w` it behaves like `fox watch`, also watching `expected.txt`, and `-` (stdin) is rejected; without `-w`, stdin input is allowed but the expected file must be a file.

## Lexical structure

- Comments: `#` to end of line.
- Statements are separated by newlines or `;`. A newline does not end a statement inside `()`, `[]`, after a binary operator, or before a line starting with `.` (so chains can span lines).
- Identifiers: `[a-zA-Z_][a-zA-Z0-9_]*`. `_` alone is the wildcard pattern.
- Keywords: `if else match while for in break continue ret and or not true false nil`.
- Numbers: `42`, `0x1f`, `0b101`, `1.5`; integer literals may exceed 64 bits. A float needs a leading digit (`0.5`, not `.5`): a leading `.` starts a lambda.
- Strings: `"..."` only. Escapes: `\n \r \t \\ \" \{`. Interpolation: `"x={x+1}"`. A character is a string of length 1.
- `$$` is the input. `$`, `$1`, `$2`, … are implicit lambda parameters.

## Values

| Type | Literal | Notes |
|---|---|---|
| nil | `nil` | Absence of a value. |
| bool | `true` `false` | |
| num | `42` `1.5` | See Numbers. |
| str | `"abc"` | Immutable. |
| list | `[1, 2]` `[]` | Also a point / vector (see Operators). |
| dict | `["a": 1]` `[:]` `[:0]` | Keys are expressions (`[k: v]` uses the variable `k`). `[:v]` is an empty dict whose missing keys read as `v`. |
| set | `&[1, 2]` `&[]` | `&[` is one unit with no space: a prefix `&` followed by `[`. After an operand `&` is the binary operator, so `s & &[1]` and `s&&[1]` intersect. |
| range | `a..b` `a..=b` `a..` `..b` | Lazy; see Ranges. |
| fn | `{x: x*2}` | See Functions. Builtins are fn values too. |

All values have **value semantics**: assigning or passing a value copies it (cheaply, copy on first write). Mutating one variable never affects another. Equality (`==`) is structural, and any value can be a dict key or set element.

Dicts and sets iterate in insertion order (removal keeps the order of the rest); `d.sort` gives a dict ordered by key, `d.sort(.[1])` by value. Equality ignores order. A set iterates as its elements, a dict as `[key, value]` pairs.

**Truthiness**: `nil`, `false`, `0`, `""`, `[]`, `[:]`, `&[]` and empty ranges are false; everything else is true. A fn has no truth value: using one as a condition (`if`, `while`, `?:`, `and`/`or`/`not` operand) or as the result of a predicate (`filter`, `any`, `all`, `count`, `find`) is an error. *Why: a fn in a condition is almost always a missing call or a nested `.` lambda.*

**Ordering**: numbers by value, strings lexicographically, lists lexicographically. Comparing values of different types (other than numbers) is an error.

### Numbers

One `num` type with three internal representations, converted automatically:

- Integers are i64; an operation that overflows promotes to a big integer (arbitrary size), and every integer result that fits in i64 is an i64 again, so equality and dict keys never distinguish the two (`2**70 / 2**10 == 1 << 60` as a literal value).
- Big integers support `+ - * / % **`, comparisons, `| & ^`, `abs sign gcd lcm pow`, `str`, `num`, `nums` and printing. Mixed with a float they become floats. Where an integer is a position or count (indexing, range bounds, `take`, `chr`, ...) a value beyond i64 is an error.
- `**` on integers is exact; a negative exponent is an error (`2.0 ** -1 == 0.5`). A result too large to hold in memory is an error.
- A float operand makes the result a float.
- `/` on two integers is floor division (`7/2 == 3`, `-7/2 == -4`). `//` is float division (`7//2 == 3.5`). *Why: AoC almost always wants integer division.*
- `%` takes the sign of the divisor (`-1 % 5 == 4`). *Why: grid wrap-around.*

### Ranges

`a..b` (end excluded), `a..=b` (end included), `a..` (unbounded), `..b` (from 0). A range with `b < a` is empty; use `.rev` to count down. A range stores no elements: `len`, `in`, indexing and `rev` are O(1). `(0..10).step(2)` is a range.

Builtins taking a sequence accept any iterable: list, range, set, dict (`[key, value]` pairs), str (characters). A dict is a sequence of pairs everywhere: `for [k, v] in d`, `d.map({[k, v]: ...})`, `d.list`, `d.max` and so on. Builtins that keep or reorder elements (`filter`, `reject`, `sort`, `rev`, `take`, `drop`, `uniq`) return the input's kind: a str gives a str (`"hello".filter(.!= "l") == "heo"`), a set a set, a dict a dict with its default (its predicate or key function gets the pair); a list gives a list, and a range a list unless stated otherwise (`rev`, `drop` and `step` keep a range). Transforming builtins (`map`, `enum`, `zip`, `windows`, …) return lists; `dict` turns a list of pairs back into a dict (`d.map(...).dict`). `k in d` still tests keys; `keys`, `vals`, `idx`, `get` and `d[k]` work on keys and values directly. Short-circuiting ones (`find`, `any`, `all`, `take`) stop early, so they work on unbounded ranges; `(0..).map(f)` does not terminate.

## Operators

From lowest to highest precedence:

| Operators | Associativity |
|---|---|
| `c ? a : b` | right |
| `or` | left |
| `and` | left |
| `not` | prefix |
| `== != < <= > >= in` `not in` | non-associative |
| `??` | right |
| `\|` | left |
| `^` | left |
| `&` | left |
| `..` `..=` | non-associative |
| `<< >>` | left |
| `+ -` | left |
| `* / // %` | left |
| `-` (negation) | prefix |
| `**` | right |
| call `f(x)`, index `x[i]`, member `x.f` | left |

`and`, `or`, `??` and `?:` short-circuit. `and`/`or` return the deciding operand (`x or 0`).

`a ?? b` is `a` unless `a` is `nil`, then `b`.

`a << b` and `a >> b` shift integers (any size) left or right by `b` bits; `>>` rounds toward negative infinity, a negative `b` is an error, and a `<<` result too large to hold in memory is an error (the same limit as `**`). Like other arithmetic they are element-wise on lists. They bind tighter than `..`, so `0..1 << 3` is `0..8`; the placement relative to `+` and `&` follows Python. *Why: bit tricks (masks, `1 << n`) without parentheses around `+`.*

**Arithmetic on lists** is element-wise; a number operand is broadcast: `[1,2] + [0,1] == [1,3]`, `[1,2] * 3 == [3,6]`. Lists of different lengths are an error.

`s * n` (or `n * s`) repeats a string: `"#" * 3 == "###"`.

**`|`, `&`, `^`, `-` by type:**

| | num | list / str | set | dict |
|---|---|---|---|---|
| `\|` | bitwise or | concatenation | union | merge, right wins |
| `&` | bitwise and | | intersection | keys in both, left values |
| `^` | bitwise xor | | symmetric difference | |
| `-` | subtraction | element-wise (list) | difference | |

`x in c`: element of a list, set or range; key of a dict; substring of a string.

### Indexing

- `xs[i]` on a list or string; a negative `i` counts from the end (`xs[-1]` is the last element). Out of bounds is an error.
- `xs[a..b]` slices lists, strings and ranges: a range as index returns a sub-list, substring or sub-range (a range gives a range in O(1), `(0..10).step(2)[1..3]` is `2, 4`). Negative bounds count from the end; `xs[-3..]` is the last three. A range may omit its start, which is then 0: `..n` is `0..n`, and `xs[..k]` is the first `k` elements. Negative bounds need a finite range: `(0..)[-3..]` is an error, `(0..)[..3]` is fine.
- `d[k]` on a dict: the value, the dict's default if `k` is missing, or an error if it has none. `d.get(k)` returns `nil` instead.

## Statements

- **Expression**: a value is computed and discarded; nothing prints implicitly (see `print` and `@`). An expression statement whose value is dropped and that is not a call (`f(x)`, `x.f`, `x.f(y)`), assignment, `if`, `match`, loop, `break`, `continue` or `ret` gets a warning ("this value is unused"). A value is dropped by a top-level statement, a statement before the last one of a block or lambda body, any statement of a loop body, and the last statement of an `if` branch or `match` arm whose own value is dropped. *Why: it catches a forgotten `print` and debugging leftovers, without stopping a run in progress.*
- **Print**: `@ e` prints the value of `e` exactly like `print(e)`. Printing a function (`@ count`, `f.print`) is an error, `dbg` and `@@` excepted. *Why: it is almost always a misspelled variable that names a builtin, or a missing call.* It is a statement valid anywhere a statement is, its value is `nil`, and it never counts as an unused value. Nothing after the `@` is an error. The expression may be an assignment, which is performed and shows the value stored: `@ x = e` and `@ [a, b] = e` show `e`, `@ x += 1` the new value of `x`, `@ d[k] += 1` the new value at `d[k]`. A line starting with `@` does not continue the previous statement (only a leading `.` does). *Why: while building a pipeline, mark the line as output at its start (`@ $$.nums.freq`) instead of moving a trailing `.print` around.*
- **Dbg**: `@@ e` writes what `dbg(e)` writes (`[line N] e` as a literal, to stderr; N is the line of the `@@`), with the same placement rules as `@`: a statement valid anywhere, value `nil`, never an unused value, nothing after it is an error. Being stderr-only, `fox expect` shows it above the result like any `dbg`. *Why: the `@` habit for debugging, marked at the start of the line.*
- **Check**: `? e` asserts that `e` is truthy (normal truthiness rules; a function is the usual error). It is a statement valid anywhere a statement is, its value is `nil`, and nothing after the `?` is an error (an assignment is not accepted). Passing prints nothing. Failing is not fatal and is not an error: a compact report goes to stderr and the script continues; at the end the exit code is 1. The report is `✗ check  path:line:col` (the expression's start, magenta when color is on), the statement's source (`? e`, on one line), then the values behind it, indented and `=`-aligned: for a comparison (`== != < <= > >= in`, `not in`) one line `<operand source> = <value>` per operand (each evaluated once); otherwise `<e source> = <value>`. Values are the truncated preview errors use; a line whose source is its own value (a literal) is left out.

  ```
  ✗ check  code.fox:17:3
    ? [0].prog_len == 6
      [0].prog_len = [0, 6]
  ```

  A line starting with `?` does not continue the previous statement. *Why: validating a helper while solving (`? f(3) == 7`) needs both sides shown, which an assert builtin, receiving only values, could not do from the syntax tree.*
- **Assignment**: `x = e` binds or rebinds `x`. The left side may be a pattern (`[a, b] = e`, `[_, x] = e`) or an index target (`d[k] = e`, `g[y][x] = e`). Compound forms: `+= -= *= /= //= %= **= |= &= ^= <<= >>=`. `d[k] += 1` reads the default of a defaulted dict. A builtin's name cannot be bound by an assignment, a parameter or a `for` pattern (`min = 1`, `{len: len}`, `for sum in xs` are errors), so a name that reads as a builtin always is one. *Why: shadowing `min`, `sum` or `step` silently turns later calls into confusing errors; renaming is cheap.*
- **`if c {...} else if c {...} else {...}`**: also an expression; a missing branch yields `nil`. `else` may start the line after the closing `}`.
- **`while c {...}`**, **`for p in xs {...}`**: `p` is a pattern. Iterating a dict yields `[k, v]` pairs (`for [k, v] in d`).
- **`match e { p: s ... }`**: also an expression. The arms are tried in order and the first whose pattern matches `e` runs; its value is the arm's. An arm is a pattern, `:` and one statement (`p: x += 1`, `p: continue`) or a block (`p: {...}`, here a block, not a lambda; `{}` is nil). Arms are separated by newlines or `;`. No matching arm is an error: end with `_:` to handle the rest. Match patterns add literals (numbers, `-n`, strings without interpolation, `true`, `false`, `nil`), which match an equal value (`==`), and repeated names: a name that appears twice must match equal values (`[a, a]` matches `[1, 1]`, not `[1, 2]`). A pattern's names are local to its arm and always bind: a name never compares with an existing variable. *Why: AoC input lines are instructions; `match line.words { ["cpy", a, b]: ... }` dispatches and destructures in one step.*

  ```
  match [c, shape[i]] {
      ["?", _]: continue
      [_, "?"]: shape[i] = c
      [a, a]: {}
      _: ret
  }
  ```
- **`break`**, **`continue`**.
- **`ret e`**: exits the innermost enclosing lambda with value `e`; bare `ret` (followed by a newline, `;` or `}`) returns `nil`. It works from inside `for`/`while` loops of that lambda, and a builtin that calls the lambda (`xs.map({...})`) just receives the value. Outside any lambda it is an error. *Why: a guard clause (`if bad {ret 0}`) replaces nesting the whole body in an `else`.*

Each block `{...}` is a scope. Assigning a name that exists in an enclosing block of the same function (for an anonymous lambda, also of the functions it shares variables with, see Capture) rebinds it; otherwise a top-level variable of that name is written (see Globals); otherwise it creates a name local to the block. The loop pattern of `for` is local to the loop. A block's value is its last statement's value.

Patterns: a name, `_`, or `[p1, p2, ...]` matching a list of exactly that length. `match` adds literals and repeated names.

## Functions

```
{x: x*2}            # one parameter
{a, b: a+b}         # several parameters
{[x, y]: x+y}       # parameters are patterns
{$*2}               # implicit parameters: $ (= $1), $2, ...; arity = highest used
{42}                # no header and no $: zero parameters
.nums.sum           # leading dot: {$.nums.sum}
.[1]                # {$[1]}
.*2                 # {$*2}
.len > 3*2          # {$.len > 3*2}
.+                  # operator with no right operand: {$1+$2}
```

- A lambda's header is `pattern, ..., pattern:` directly after `{`. The body is a sequence of statements; its value is the last one's.
- A leading-dot lambda covers a postfix chain (possibly empty: `.[1]`, `.f(x)`, and a call `.(x)`: `fs.map(.(x))` calls each function on `x`) and at most one binary operator with its right operand, parsed at that operator's precedence. It cannot be the left operand of another operator: `.>1 and .<3` and `.*2+1` are errors; write `{$>1 and $<3}`. *Why: a short form that stops after one operation is unambiguous at a glance.*
- **Optional parameters**: a trailing parameter marked `name?` may be omitted and is then `nil`: `{x, n?: x * (n ?? 2)}`. Optional parameters come after the required ones (a parse error otherwise), and only plain names can be optional, not patterns. Too few required or too many arguments is an arity error ("takes 1 to 2 arguments"). Builtins mark theirs the same way in their signature (`sort(xs, f?)`).
- **Spread**: a function with two or more required parameters (including `$1..$n` and `.+`-style lambdas) that is called with a single list argument whose length fits its parameters gets the elements as arguments: `d.filter({k, v: v > 0})`, `[[1, 2], [3, 4]].map(.+) == [3, 7]`, `a.zip(b).map(.*).sum`. It applies only where the call would otherwise be an arity error, so ordinary calls are unchanged; a list of another length keeps the arity error, with a hint naming the length. Builtins are never spread targets. *Why: pairs from dicts, `zip`, `enum` and `cross` flow into named parameters without `{[a, b]: ...}`.*
- **Call**: `f(a, b)`. **Method call**: `a.f(b)` is `f(a, b)`; `a.f` is `f(a)`. `a.{...}` applies an inline lambda. Calling with the wrong number of arguments is an error.
- **Named functions** are assignments: `sq = {$*$}`.
- **Globals**: top-level names are read when a function runs, so recursion, mutual recursion and globals defined later work. A function that assigns a name (`x = e`, `x += e`, `[a, b] = e`, `x[k] = e`) with no local of its own but an existing top-level variable writes that variable, so a global counter or `seen` set works from any function:

  ```
  seen = &[]
  dfs = {p: if p in seen {ret}; seen |= &[p]; nbrs(p).map(dfs)}
  ```

  Parameters and `for` patterns always declare locals, so `{n: n + 1}` leaves a global `n` alone. Beware the converse: a helper variable that shares its name with a top-level variable writes that variable.
- **Capture**: for the locals of enclosing functions and top-level blocks, a lambda is named or anonymous.
  - A **named** lambda is the direct right side of an assignment (`f = {...}`, `d[k] = {...}`) or the direct argument of `memo` (`memo({...})`, `{...}.memo`). It gets copies of the enclosing locals it uses, made when it is created, so assigning one is an error. *Why: a named function is a unit of its own, whose result depends only on its arguments, the values it was made with and globals.*
  - Every other lambda is **anonymous** (inline): a callback (`xs.map({...})`), a list element, a returned lambda, `a.{...}`, a leading-dot lambda. It shares the variables of its enclosing scopes, up to the nearest enclosing named lambda or the script: it reads their current values and its assignments update them, also after it escapes (stored or returned). Its parameters and `for` patterns are its own; a name it assigns that no enclosing scope has (and no global) is local to it, so the enclosing function cannot read it afterwards (an unknown name). *Why: a callback that counts, collects or marks `seen` reads like a loop body.*

  ```
  f = {xs: c = 0; xs.map({x: c += 1}); c}   # f(xs) == xs.len
  mk = {c = 0; {c += 1; c}}                 # the returned lambda keeps sharing `c`
  k = mk(); [k(), k()]                      # [1, 2]
  g = {n = 0; inc = {n += 1}}               # error: `inc` is named, its `n` is a copy
  ```

  Only variables are shared; values keep value semantics. A `for` pattern is fresh in each iteration, so `fs = []; for i in 0..3 { fs |= [{i}] }; fs.map({f: f()})` is `[0, 1, 2]`.

Example: a memoized recursive function.

```
fib = memo({n: n < 2 ? n : fib(n-1) + fib(n-2)})
fib(90).print
```

## Builtins

Every builtin is a function value, so `f(x, ...)` and `x.f(...)` are the same call; the first parameter is the receiver. Builtins taking a sequence accept any iterable (see Ranges).

**Signature notation.** `name(param: type, ...) → type`. Types: `num str bool nil list dict set range fn any`; `iter` is anything iterable (list, range, set, dict pairs, str characters). Brackets give element types: `list[num]`, `dict[str, num]`, a pair is `[any, num]` (`iter[[any, num]]`). `a | b` is a union. A function parameter shows its shape with parameter names: `x → bool`, `(acc, x) → any`. A predicate parameter is written `any | x → bool`: a function is called on each element and its result is the verdict; any other value `v` stands for `{$ == v}` (structural equality, so `xs.count("#")`, `xs.find(0)`, `"hello".filter("l") == "ll"`, and on a dict `d.filter([k, v])` compares the pair). *Why: counting and finding a given value is the common case, and `{$ == v}` is noise there.*

**Lifting.** A builtin whose entry ends with "Maps over lists." is lifted: when its first argument is a list, it is applied to every element (recursively through nested lists) with the other arguments unchanged, and the results form a list of the same shape. `["1", ["2", "3"]].num == [1, [2, 3]]`, `[" a ", "b "].trim == ["a", "b"]`, `[].abs == []`. Only lists lift (not sets, ranges or dicts), and only the first parameter. A signature shows the scalar form; an error inside a lifted call points at the call and shows the offending element. *Why: parsing input is mostly a per-line, per-block map; `$$.lines.num` replaces `$$.lines.map(.num)`.* `sub` is not lifted, since a list argument means a list of elements to replace. *Why: `$$.sub(a, b).lines` replaces in the whole input before splitting, and `.map(.sub(a, b))` covers per-element use.*

The list below is generated from the registry in `src/builtins` (`just docs`), which is also what the editor extension shows.

<!-- builtins:begin -->
<!-- Generated from the registry in `src/builtins`; edit the docs there and run `just docs`. -->

### Parsing

- `lines(s: str) → list[str]`: Splits `s` into lines; a trailing newline adds no empty line. Maps over lists.
  Example: `"a\nb\n".lines  # ["a", "b"]`
- `paras(s: str) → list[str]`: Splits `s` into blank-line separated blocks; inner line breaks are kept. Maps over lists.
  Example: `"a\nb\n\nc".paras  # ["a\nb", "c"]`
- `words(s: str) → list[str]`: Splits `s` on runs of whitespace. Maps over lists.
  Example: `"a  b\tc".words  # ["a", "b", "c"]`
- `chars(s: str) → list[str]`: The characters of `s`, each a one-character str. Maps over lists.
  Example: `"abc".chars  # ["a", "b", "c"]`
- `nums(s: str) → list[num]`: All signed integers in `s`. A `-` is a sign unless it directly follows a letter or digit, so `"2-4"` gives `[2, 4]`. Maps over lists.
  Example: `"x=-5, 2-4".nums  # [-5, 2, 4]`
- `split(s: str, sep: str | list[str]) → list[str]`: Splits `s` at every occurrence of `sep`, or of any separator in a list of them (the longest wins where several match); empty pieces are kept, an empty separator is an error. Maps over lists.
  Example: `"a,b,,c".split(",")  # ["a", "b", "", "c"]`
- `scan(s: str, pattern: str | dict[str, fn]) → any`: Matches all of `s` against `pattern`, where each `_` or `#` is a hole and the text between holes must match exactly. `_` captures anything, as a num if it is an integer literal (`-5`, `+5`, `007`) and a str otherwise; `#` captures only an integer literal, as a num. Returns the captures as a list, or `nil` if `s` does not match. A hole takes at least one character, as few as possible; a final hole takes the rest. `__` and `##` stand for a literal `_` and `#`. Two adjacent holes are an error. With a dict of patterns to functions, the patterns are tried in order and the first that matches calls its function with the captures as arguments: the result is its value, or `nil` if no pattern matches. Maps over lists.
  Example: `"move 3 from 1 to 2".scan("move # from _ to _")  # [3, 1, 2]`
- `grid(s: str) → dict[[num, num], str]`: A dict `[x, y]: char` of the lines of `s`; x is the column, y the row (down). Maps over lists.
  Example: `"ab\ncd".grid[[1, 0]]  # "b"`

### Sequences

- `map(xs: iter, f: x → any) → list`: A list of `f(x)` for each element. Needs a finite sequence.
  Example: `[1, 2, 3].map(.*2)  # [2, 4, 6]`
- `filter(xs: iter, f: any | x → bool) → list | str | set | dict`: The elements for which `f(x)` is true. A str gives a str, a set a set, a dict a dict (`f` gets the `[k, v]` pair, the default is kept). A non-function `f` keeps the elements equal to it. A predicate returning a function is an error.
  Example: `[1, 5, 2, 7].filter(.>2)  # [5, 7]`
- `reject(xs: iter, f: any | x → bool) → list | str | set | dict`: The complement of `filter`: the elements for which `f(x)` is false. A non-function `f` removes the elements equal to it, e.g. the `nil`s of failed `scan`s.
  Example: `[1, nil, 2].reject(nil)  # [1, 2]`
- `reduce(xs: iter, f: (acc, x) → any) → any`: Folds with `f(acc, x)`, starting from the first element. An empty sequence is an error; use `fold`.
  Example: `[1, 2, 3].reduce(.+)  # 6`
- `fold(xs: iter, init: any, f: (acc, x) → any) → any`: Folds with `f(acc, x)` from `init`; works on empty sequences.
  Example: `[1, 2, 3].fold(10, .+)  # 16`
- `acc(xs: iter, init: any, f: (acc, x) → any) → list`: Like `fold`, but returns every intermediate accumulator, starting with `init`: `len(xs) + 1` elements, `[init]` for an empty sequence. Prefix sums: `p = xs.acc(0, .+)`, then `sum(xs[a..b]) == p[b] - p[a]`. Walks: `moves.acc([0, 0], .+)` gives every position, the start included. Needs a finite sequence.
  Example: `[3, 1, 4].acc(0, .+)  # [0, 3, 4, 8]`
- `sum(xs: iter[num | list], f?: x → num | list) → num | list`: Adds the elements with `+` (element-wise for lists); with `f`, adds `f(x)` instead. An empty sequence gives 0.
  Example: `["ab", "cde"].sum(len)  # 5`
- `mean(xs: iter[num | list], f?: x → num | list) → num | list`: The sum divided by the count with `//`, so always a float (element-wise for lists); with `f`, the mean of `f(x)`. An empty sequence is an error.
  Example: `[1, 2, 3, 4].mean  # 2.5`
- `prod(xs: iter[num], f?: x → num) → num`: Multiplies the elements with `*`; with `f`, multiplies `f(x)` instead. An empty sequence gives 1.
  Example: `(1..=5).prod  # 120`
- `min(xs: iter | any, f?: x → any | any) → any`: The smallest element (numbers, strings and lists of those compare); with `f`, the element with the smallest `f(x)`, the first on ties. An empty sequence is an error. With a second argument that is not a function, the smaller of the two values: `a.min(b)`.
  Example: `["bb", "a", "ccc"].min(len)  # "a"`
- `max(xs: iter | any, f?: x → any | any) → any`: The largest element; with `f`, the element with the largest `f(x)`, the first on ties. An empty sequence is an error. With a second argument that is not a function, the larger of the two values: `a.max(b)`.
  Example: `["b", "c", "a"].max  # "c"`
- `count(xs: iter, f: any | x → bool) → num`: How many elements satisfy `f`; a non-function `f` counts the elements equal to it.
  Example: `[1, 5, 2, 7].count(.>2)  # 2`
- `any(xs: iter, f: any | x → bool) → bool`: True if some element satisfies `f` (or equals it, if it is not a function). Stops early, so it works on unbounded ranges.
  Example: `(1..).any(.>10)  # true`
- `all(xs: iter, f: any | x → bool) → bool`: True if every element satisfies `f` (or equals it, if it is not a function). Stops early.
  Example: `[2, 4].all({$%2 == 0})  # true`
- `find(xs: iter, f: any | x → bool) → any`: The first element satisfying `f` (or equal to it, if it is not a function), or `nil`. Stops early, so it works on unbounded ranges.
  Example: `(1..).find({$*$ > 50})  # 8`
- `sort(xs: iter, f?: x → any) → list | str | set | dict`: Stable ascending sort, by the key `f(x)` when given (on a dict `f` gets the `[k, v]` pair). A str gives a str, a set a set, a dict a dict (by key without `f`; `d.sort(.[1])` orders by value; default kept), anything else a list. Mixed types are an error.
  Example: `["bb", "a", "ccc"].sort(len)  # ["a", "bb", "ccc"]`
- `rev(xs: iter) → list | str | set | range | dict`: Reverses a sequence: a str gives a str, a set a set, a range a range (counting down), a dict a dict, anything else a list.
  Example: `[1, 2, 3].rev  # [3, 2, 1]`
- `rot(xs: list | str, k: num) → list | str`: Rotates left by `k`: the element at index `k` becomes the first. A negative `k` rotates right (`rot(-1)` moves the last element to the front); `k` wraps around the length. A str gives a str.
  Example: `[1, 2, 3, 4, 5].rot(2)  # [3, 4, 5, 1, 2]`
- `take(xs: iter, n: num) → list | str | set | dict`: The first `n` elements (a str gives a str, a set a set, a dict a dict). A negative `n` takes the last `-n` elements, like `xs[-n..]`; it needs a finite sequence. A positive `n` stops early, so `(0..).take(n)` works.
  Example: `[1, 2, 3, 4].take(-2)  # [3, 4]`
- `drop(xs: iter, n: num) → list | str | set | range | dict`: All but the first `n` elements (a str gives a str, a set a set, a range stays a range, a dict a dict). A negative `n` drops the last `-n` elements instead, like `xs[..-n]`; it needs a finite sequence.
  Example: `[1, 2, 3, 4].drop(2)  # [3, 4]`
- `rep(v: any, n: num) → list`: A list of `n` copies of `v`; a negative `n` is an error. To repeat a str into a str, use `s * n`.
  Example: `0.rep(3)  # [0, 0, 0]`
- `flat(xs: iter, n?: num) → list`: Splices the list elements `n` levels deep (default 1); every other element (str, set, range, dict) is kept as is. A dict's `[k, v]` pairs are lists, so they are spliced. A negative `n` is an error.
  Example: `[[1, 2], 3, [], [4]].flat  # [1, 2, 3, 4]`
- `len(xs: iter) → num`: The number of elements, or characters of a str; an unbounded range is an error.
  Example: `"héllo".len  # 5`
- `enum(xs: iter) → list[[num, any]]`: `[i, x]` pairs, counting from 0.
  Example: `["a", "b"].enum  # [[0, "a"], [1, "b"]]`
- `zip(xs: iter, ys: iter) → list[[any, any]]`: `[x, y]` pairs by position, up to the shorter sequence. (`cross` pairs everything with everything.)
  Example: `[1, 2, 3].zip([4, 5])  # [[1, 4], [2, 5]]`
- `step(xs: iter, n: num) → list | range`: Every `n`-th element, starting with the first; on a range the result is still a range. `n` must be at least 1.
  Example: `[1, 2, 3, 4, 5].step(2)  # [1, 3, 5]`
- `transpose(xs: list[list | str]) → list[list | str]`: Rows become columns. A list of lists gives lists, a list of strings gives strings. Rows of different lengths, or a mix of lists and strings, are an error.
  Example: `[[1, 2], [3, 4]].transpose  # [[1, 3], [2, 4]]`
- `windows(xs: iter, n: num) → list[list | str]`: Every run of `n` consecutive elements, sliding by one; empty if `n` exceeds the length. Strings give strings. `n` must be at least 1.
  Example: `[1, 2, 3].windows(2)  # [[1, 2], [2, 3]]`
- `chunks(xs: iter, n: num, pad?: any) → list[list | str]`: Consecutive pieces of `n` elements; the last may be shorter, unless `pad` is given: it is then filled up to `n` with copies of `pad` (`nil` included). Strings give strings. `n` must be at least 1.
  Example: `[1, 2, 3].chunks(2, 0)  # [[1, 2], [3, 0]]`
- `idx(xs: list | str | dict, x: any) → num | nil`: The first match, or `nil`. A list: index of the element. A str: character index of the substring `x`. A dict: the first key whose value is `x`.
  Example: `"hello".idx("ll")  # 2`
- `del(c: list | dict | set, k: any) → list | dict | set`: Removes by address, the thing you would index with, and returns the result. A list: the element at index `k` (negative counts from the end; out of range is an error). A dict: the key `k`, keeping the default. A set: the element `k`. A missing dict key or set element leaves it unchanged.
  Example: `[10, 20, 30].del(1)  # [10, 30]`
- `ins(xs: list, i: num, v: any) → list`: Inserts `v` so that it ends up at index `i`; `i` may equal the length (append). A negative `i` counts from the end as in indexing, so `-1` inserts before the last element. Outside `-len..=len` is an error.
  Example: `[10, 30].ins(1, 20)  # [10, 20, 30]`

### Dicts

- `keys(d: dict) → list`: The keys of a dict, in insertion order.
  Example: `["a": 1, "b": 2].keys  # ["a", "b"]`
- `vals(d: dict) → list`: The values of a dict, in insertion order.
  Example: `["a": 1, "b": 2].vals  # [1, 2]`
- `get(d: dict | list | str, k: any) → any`: `d[k]` that gives `nil` instead of an error when missing, and ignores a dict default. Also works on lists and strs (out of bounds gives `nil`).
  Example: `["a": 1].get("b")  # nil`

### Conversions

- `str(x: any, base?: num) → str`: Converts to a str as `print` shows it (strings raw, other values as literals). With `base` (2 to 36), `x` must be an integer and is written in that base with lowercase digits and a `-` for negatives.
  Example: `[1, "a"].str  # "[1, \"a\"]"`
- `num(x: str | num | bool, base?: num) → num`: Parses a whole str (surrounding whitespace ignored) as an integer or float; a num passes through; `true` is 1 and `false` is 0. A str that is not exactly one number is an error: `nums` extracts the numbers of a text. With `base` (2 to 36), `x` must be a str of digits in that base (any case, optional leading `-`), parsed as an integer of any size. Maps over lists.
  Example: `"42".num  # 42`
- `float(x: str | num) → num`: Converts to a float (parsing a str); a value beyond the float range is an error.
  Example: `"3".float  # 3.0`
- `list(xs: iter) → list`: Collects any finite iterable into a list (a dict gives its `[k, v]` pairs, a range its numbers).
  Example: `(1..4).list  # [1, 2, 3]`
- `dict(xs: iter[[any, any]]) → dict`: Builds a dict from `[key, value]` pairs; the last of equal keys wins. A dict passes through unchanged (default kept). An element that is not a 2-element list is an error.
  Example: `["x", "y"].zip([1, 2]).dict  # ["x": 1, "y": 2]`
- `set(xs: iter) → set`: Collects any finite iterable into a set.
  Example: `[1, 2, 1].set  # &[1, 2]`

### Strings

- `trim(s: str) → str`: Removes whitespace at both ends. Maps over lists.
  Example: `"  hi ".trim  # "hi"`
- `join(xs: iter, sep?: str) → str`: Joins the elements with `sep` (none when omitted); strings raw, other values as literals.
  Example: `[1, 2, 3].join("-")  # "1-2-3"`
- `sub(x: str | list, a: any | x → bool | dict, b?: any) → str | list`: On a str, replaces every occurrence of `a` with `b` (both strs; an empty `a` is an error). On a list, replaces each element matching `a` with `b`; as in `filter`, a non-function `a` matches the elements equal to it. With a dict instead of `a` and `b`, all its substitutions happen at once: in a str in one left-to-right pass where the longest key wins and replaced text is not rescanned (keys are non-empty strs, values shown like `str`), in a list for each element that is a key. The dict's default is ignored.
  Example: `[1, 0, 2].sub(0, 9)  # [1, 9, 2]`
- `starts(s: str, prefix: str) → bool`: True if `s` begins with `prefix`. Maps over lists.
  Example: `"hello".starts("he")  # true`
- `ends(s: str, suffix: str) → bool`: True if `s` ends with `suffix`. Maps over lists.
  Example: `"hello".ends("lo")  # true`
- `upper(s: str) → str`: Upper-cases `s`. Maps over lists.
  Example: `"abc".upper  # "ABC"`
- `lower(s: str) → str`: Lower-cases `s`. Maps over lists.
  Example: `"ABC".lower  # "abc"`
- `ord(s: str) → num`: The code point of a one-character str; any other length is an error. Maps over lists.
  Example: `"a".ord  # 97`
- `chr(n: num) → str`: The one-character str for a code point; an invalid code point is an error. Maps over lists.
  Example: `(97).chr  # "a"`

### Grouping

- `group(xs: iter, f: x → any) → dict[any, list]`: A dict from `f(x)` to the list of elements with that key, in first-seen order.
  Example: `[1, 2, 3, 4].group({$%2})  # [1: [1, 3], 0: [2, 4]]`
- `freq(xs: iter) → dict[any, num]`: A dict from each element to how often it occurs, in first-seen order.
  Example: `"abca".freq  # ["a": 2, "b": 1, "c": 1]`
- `uniq(xs: iter, f?: x → any) → list | str | set | dict`: The elements without duplicates, first occurrences in order; with `f`, the first element of each key `f(x)` (on a dict `f` gets the `[k, v]` pair). A str gives a str, a set a set, a dict a dict (default kept), anything else a list.
  Example: `[1, 2, 1, 3].uniq  # [1, 2, 3]`

### Math

- `abs(x: num) → num`: Absolute value. Maps over lists.
  Example: `(-3).abs  # 3`
- `sign(x: num) → num`: `-1`, `0` or `1`, an integer. Maps over lists.
  Example: `(-7).sign  # -1`
- `gcd(a: num, b: num) → num`: Greatest common divisor of two integers, never negative. `reduce(gcd)` folds a list.
  Example: `gcd(12, 18)  # 6`
- `lcm(a: num, b: num) → num`: Least common multiple of two integers, never negative. `reduce(lcm)` folds a list.
  Example: `lcm(4, 6)  # 12`
- `pow(b: num, e: num, m: num) → num`: `b ** e % m` for integers without the huge intermediate: `e >= 0`, `m > 0`, result in `[0, m)`.
  Example: `pow(3, 4, 5)  # 1`
- `sqrt(x: num) → num`: Square root, always a float; a negative number is an error. Maps over lists.
  Example: `16.sqrt  # 4.0`
- `floor(x: num) → num`: Rounds down to an integer (an integer passes through); a float beyond i64 gives a big integer. Maps over lists.
  Example: `2.7.floor  # 2`
- `ceil(x: num) → num`: Rounds up to an integer (an integer passes through). Maps over lists.
  Example: `2.1.ceil  # 3`
- `round(x: num, digits?: num) → num`: Rounds to an integer, halves away from zero (an integer passes through). With `digits`, rounds a float to that many decimals and stays a float. Maps over lists.
  Example: `(2 // 3).round(2)  # 0.67`

### Combinatorics

- `perms(xs: iter) → list[list]`: All orderings as lists, in positional lexicographic order, so repeated values repeat. At most 11 elements.
  Example: `[1, 2, 3].perms.len  # 6`
- `combs(xs: iter, k: num) → list[list]`: All `k`-element subsets in input order.
  Example: `[1, 2, 3].combs(2)  # [[1, 2], [1, 3], [2, 3]]`
- `cross(xs: iter, ys: iter | num) → list[list]`: Cartesian product as pairs, `xs` varying slowest. With a num `n` instead of `ys`, every list of `n` elements of `xs` (the product of `n` copies of `xs`), at most 10,000,000 of them.
  Example: `[1, 2].cross([3, 4])  # [[1, 3], [1, 4], [2, 3], [2, 4]]`

### Grids

- `ortho(p: list[num]) → list[list[num]]`: The 2N orthogonal neighbors of an N-dimensional integer point. In 2D (y grows downward) the order is clockwise from up: up, right, down, left. Other dimensions go per axis, `-1` then `+1`.
  Example: `[0, 0].ortho  # [[0, -1], [1, 0], [0, 1], [-1, 0]]`
- `ring(p: list[num]) → list[list[num]]`: All 3^N-1 neighbors of an N-dimensional integer point. In 2D the order is clockwise from up (up, up-right, right, ...). Other dimensions list the offsets in lexicographic order (`-1 < 0 < 1`).
  Example: `[0, 0].ring.len  # 8`
- `dims(points: list[[num, num]] | set[[num, num]] | dict[[num, num], any]) → list[num]`: The size `[w, h]` of the bounding box of the points, as `plot` draws it; `$$.grid.dims` is the input's width and height. No points give `[0, 0]`.
  Example: `"abc\ndef".grid.dims  # [3, 2]`
- `cells(size: list[num]) → list[list[num]]`: Every point `[x, y]` of a `[w, h]` box from `[0, 0]`, row by row like `grid`'s keys. A grid of `.` is `[w, h].cells.map({[$, "."]}).dict`.
  Example: `[2, 2].cells  # [[0, 0], [1, 0], [0, 1], [1, 1]]`
- `plot(points: list[[num, num]] | set[[num, num]] | dict[[num, num], any], full?: str, empty?: str) → str`: Draws the bounding box of the points, one line per row, joined by `\n` (no trailing newline); same coordinates as `grid` (x the column, y the row, down). A list or set of integer `[x, y]` points draws `full` (default `"#"`) at each and `empty` (default `"."`) elsewhere. A dict `[x, y]: v` draws its values instead (strs raw, others as literals) and ignores `full`, so `$$.grid.plot` gives a rectangular input back. No points give `""`.
  Example: `[[0, 0], [2, 1]].plot  # "#..\n..#"`

### Graphs

- `bfs(start: any | set, next: dict | node → iter) → dict[any, num]`: Breadth-first search. `next(node)` returns an iterable of neighbors. Gives a dict from every reachable node to its distance in steps, in discovery order (`start` first, at 0). A set `start` holds several sources, all at 0, so distances are to the nearest one. A dict `next` maps nodes to their neighbors; a node it lacks has none (or the dict's default).
  Example: `bfs(0, {n: n < 3 ? [n+1] : []})  # [0: 0, 1: 1, 2: 2, 3: 3]`
- `dijkstra(start: any | set, next: dict | node → iter[[any, num]]) → dict[any, num]`: Shortest paths. `next(node)` returns an iterable of `[node, cost]` pairs with costs of at least 0. Gives a dict from every reachable node to its minimal cost, in settling order; unreachable nodes are absent. A set `start` holds several sources, all at cost 0. A dict `next` maps nodes to their pairs, as for `bfs`.
  Example: `dijkstra(0, {n: n < 2 ? [[n+1, 2]] : []})  # [0: 0, 1: 2, 2: 4]`

### Output and memo

- `print(x: any) → any`: Writes `x` to stdout, newline-terminated (strings raw, other values as literals); a function is an error. Returns `x`, so it can sit in the middle of a chain; `@ x` prints the same way as a statement.
  Example: `"hi".print.len  # 2`
- `dbg(x: any) → any`: Writes `[line N] x` (as a literal) to stderr and returns `x`, so it can sit in the middle of a chain.
  Example: `[1, 2].dbg.len  # 2`
- `memo(f: fn) → fn`: A function that caches results by its argument list. Recursion through the global name hits the cache.
  Example: `fib = memo({n: n < 2 ? n : fib(n-1) + fib(n-2)}); fib(50)  # 12586269025`

<!-- builtins:end -->

## Errors

Parse and runtime errors stop the script with exit code 1 (output printed before the error is kept). Warnings (`warning: ...`, same format) are printed to stderr before the script runs and do not stop it or change its exit code; `fox check` prints them too and exits 0 when there are only warnings. A failed `?` check is not an error: it uses its own compact format (§ Statements, Check) and does not stop the script, which then exits 1 at its end. A check whose expression itself errors is a runtime error: it stops the script, and counts as a failed check. Every error shows what went wrong, where, and when possible why and how to fix it:

```
error: cannot add list and str
 --> day5.fox:3:14
  |
3 | x = stacks + line
  |     ------ ^ ---- str
  |     |
  |     list
  = hint: `|` concatenates; `+` is element-wise on lists
```

- The location is the exact span of the offending expression, with labeled secondary spans when several values are involved.
- Values in messages show their type and a short, truncated rendering (`[1, 2, 3, …] (list of 120)`).
- Runtime errors inside functions add a short call trace: the calls leading to the error, innermost first, with repeated frames collapsed (`fib (×85)`). A function a builtin calls back shows `called by <builtin> at` the builtin's call.
- Parse errors name what was expected and what was found (`expected ')' to close '(' at 2:5, found newline`), and the parser reports one error per statement rather than a cascade.
- On a terminal (stderr is a terminal and `NO_COLOR` is unset) errors are colored rustc-style; the text is otherwise identical, so editors that strip escapes match `error:` and `-->` as usual.
- Common mistakes get a targeted hint: unknown name (closest existing name or builtin), wrong argument count (the function's parameters), missing dict key (whether the dict has a default; `get`; for a range index, `take`), a callback whose parameters do not fit what the builtin passes (the shape from its signature: `` `fold` calls its function as `f(acc, x)` ``), `.5` literal, `=` vs `==` in a condition.
