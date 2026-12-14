# Fox language reference

Fox is a small, dynamically typed, interpreted language for solving Advent of Code puzzles concisely. A script reads one input string and prints results with `print`.

```
s = $$.paras.map(.ints.sum).sort.rev
s[0].print
s.take(3).sum.print
```

## Running

`fox script.fox input.txt` runs `script.fox` with the content of `input.txt` bound to `$$`; `fox script.fox -` reads it from stdin instead. With no input argument `$$` is `""` (stdin is never read implicitly). Scripts have no file or I/O access: input in, output out.

`fox check script.fox` only lexes and parses: syntax errors are printed like a run's (`--> script.fox:line:col`, the path as given) with exit code 1; a clean file prints nothing and exits 0. Runtime errors are not detected. *Why: editor integration without running the script.*

## Lexical structure

- Comments: `#` to end of line.
- Statements are separated by newlines or `;`. A newline does not end a statement inside `()`, `[]`, after a binary operator, or before a line starting with `.` (so chains can span lines).
- Identifiers: `[a-zA-Z_][a-zA-Z0-9_]*`. `_` alone is the wildcard pattern.
- Keywords: `if else while for in break continue and or not true false nil`.
- Numbers: `42`, `0x1f`, `0b101`, `1.5`; integer literals may exceed 64 bits. A float needs a leading digit (`0.5`, not `.5`): a leading `.` starts a lambda.
- Strings: `"..."` only. Escapes: `\n \t \\ \" \{`. Interpolation: `"x={x+1}"`. A character is a string of length 1.
- `$$` is the input. `$`, `$1`, `$2`, … are implicit lambda parameters.

## Values

| Type | Literal | Notes |
|---|---|---|
| nil | `nil` | Absence of a value. |
| bool | `true` `false` | |
| num | `42` `1.5` | See Numbers. |
| str | `"abc"` | Immutable. |
| list | `[1, 2]` `[]` | Also a point / vector (see Operators). |
| dict | `[a: 1]` `[:]` `[:0]` | `[:v]` is an empty dict whose missing keys read as `v`. |
| set | `@[1, 2]` `@[]` | |
| range | `a..b` `a..=b` `a..` | Lazy; see Ranges. |
| func | `{x: x*2}` | See Functions. Builtins are func values too. |

All values have **value semantics**: assigning or passing a value copies it (cheaply, copy on first write). Mutating one variable never affects another. Equality (`==`) is structural, and any value can be a dict key or set element.

Dicts and sets iterate in insertion order (removal keeps the order of the rest); `d.sort` gives a dict ordered by key. Equality ignores order.

**Truthiness**: `nil`, `false`, `0`, `""`, `[]`, `[:]`, `@[]` and empty ranges are false; everything else is true. A func has no truth value: using one as a condition (`if`, `while`, `?:`, `and`/`or`/`not` operand) or as the result of a predicate (`filter`, `any`, `all`, `count`, `find`) is an error. *Why: a func in a condition is almost always a missing call or a nested `.` lambda.*

**Ordering**: numbers by value, strings lexicographically, lists lexicographically. Comparing values of different types (other than numbers) is an error.

### Numbers

One `num` type with three internal representations, converted automatically:

- Integers are i64; an operation that overflows promotes to a big integer (arbitrary size), and every integer result that fits in i64 is an i64 again, so equality and dict keys never distinguish the two (`2**70 / 2**10 == 1 << 60` as a literal value).
- Big integers support `+ - * / % **`, comparisons, `| & ^`, `abs sign gcd lcm pow`, `str`, `num`, `ints` and printing. Mixed with a float they become floats. Where an integer is a position or count (indexing, range bounds, `take`, `chr`, ...) a value beyond i64 is an error.
- `**` on integers is exact; a negative exponent is an error (`2.0 ** -1 == 0.5`). A result too large to hold in memory is an error.
- A float operand makes the result a float.
- `/` on two integers is floor division (`7/2 == 3`, `-7/2 == -4`). `//` is float division (`7//2 == 3.5`). *Why: AoC almost always wants integer division.*
- `%` takes the sign of the divisor (`-1 % 5 == 4`). *Why: grid wrap-around.*

### Ranges

`a..b` (end excluded), `a..=b` (end included), `a..` (unbounded). A range with `b < a` is empty; use `.rev` to count down. A range stores no elements: `len`, `in`, indexing and `rev` are O(1). `(0..10).step(2)` is a range.

Builtins taking a sequence accept any iterable: list, range, set, dict (keys), str (characters). Transforming builtins (`map`, `filter`, `sort`, …) return lists. Short-circuiting ones (`find`, `any`, `all`, `take`) stop early, so they work on unbounded ranges; `(0..).map(f)` does not terminate.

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
| `+ -` | left |
| `* / // %` | left |
| `-` (negation) | prefix |
| `**` | right |
| call `f(x)`, index `x[i]`, member `x.f` | left |

`and`, `or`, `??` and `?:` short-circuit. `and`/`or` return the deciding operand (`x or 0`).

`a ?? b` is `a` unless `a` is `nil`, then `b`.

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
- `xs[a..b]` slices: a range as index returns a sub-list or substring. Negative bounds count from the end; `xs[-3..]` is the last three.
- `d[k]` on a dict: the value, the dict's default if `k` is missing, or an error if it has none. `d.get(k)` returns `nil` instead.

## Statements

- **Expression**: a value is computed and discarded; nothing prints implicitly (see `print`). At the top level, an expression statement that is not a call (`f(x)`, `x.f`, `x.f(y)`), assignment, `if`, loop, `break` or `continue` is an error ("this value is unused"). *Why: it catches a forgotten `print`.*
- **Assignment**: `x = e` binds or rebinds `x`. The left side may be a pattern (`[a, b] = e`, `[_, x] = e`) or an index target (`d[k] = e`, `g[y][x] = e`). Compound forms: `+= -= *= /= |= &=`. `d[k] += 1` reads the default of a defaulted dict.
- **`if c {...} else if c {...} else {...}`**: also an expression; a missing branch yields `nil`.
- **`while c {...}`**, **`for p in xs {...}`**: `p` is a pattern. Iterating a dict yields keys; `d.items` yields `[k, v]` pairs.
- **`break`**, **`continue`**.

Each block `{...}` is a scope. Assigning a name that exists in an enclosing block of the same function rebinds it; otherwise it creates a name local to the block. The loop pattern of `for` is local to the loop. A block's value is its last statement's value.

Patterns: a name, `_`, or `[p1, p2, ...]` matching a list of exactly that length.

## Functions

```
{x: x*2}            # one parameter
{a, b: a+b}         # several parameters
{[x, y]: x+y}       # parameters are patterns
{$*2}               # implicit parameters: $ (= $1), $2, ...; arity = highest used
{42}                # no header and no $: zero parameters
.ints.sum           # leading dot: {$.ints.sum}
.[1]                # {$[1]}
.*2                 # {$*2}
.len > 3*2          # {$.len > 3*2}
.+                  # operator with no right operand: {$1+$2}
```

- A lambda's header is `pattern, ..., pattern:` directly after `{`. The body is a sequence of statements; its value is the last one's.
- A leading-dot lambda covers a postfix chain (possibly empty: `.[1]`, `.f(x)`) and at most one binary operator with its right operand, parsed at that operator's precedence. It cannot be the left operand of another operator: `.>1 and .<3` and `.*2+1` are errors; write `{$>1 and $<3}`. *Why: a short form that stops after one operation is unambiguous at a glance.*
- **Call**: `f(a, b)`. **Method call**: `a.f(b)` is `f(a, b)`; `a.f` is `f(a)`. `a.{...}` applies an inline lambda. Calling with the wrong number of arguments is an error.
- **Named functions** are assignments: `sq = {$*$}`.
- **Capture**: a lambda copies the local variables it uses when it is created. Top-level names are looked up when it is called, so recursion and mutual recursion work and functions may use globals defined later. A function cannot modify its caller's variables; it returns new values.

```
fib = memo({n: n < 2 ? n : fib(n-1) + fib(n-2)})
fib(90).print
```

## Builtins

Grouped by area; `x.f(a)` form shown.

- **Parsing**: `s.lines` `s.paras` (blank-line separated blocks) `s.words` (whitespace separated) `s.chars` `s.ints` (all signed integers in `s`) `s.split(sep)` `s.grid` (dict `[[x, y]: char]`)
- **Sequences**: `map(f)` `filter(f)` `reduce(f)` `fold(init, f)` `sum` `prod` `min` `max` `count(f)` `any(f)` `all(f)` `find(f)` `sort` `sortby(f)` (on a dict: by key, returning a dict; on a set: a set; otherwise a list) `rev` `take(n)` `drop(n)` `zip(ys)` `enum` (`[i, x]` pairs) `len`
  - `transpose`: rows become columns. A list of lists gives a list of lists, a list of strings gives a list of strings. Rows of different lengths, or a mix of lists and strings, are an error.
  - `windows(n)`: every run of `n` consecutive elements, sliding by one (`[1,2,3].windows(2) == [[1,2],[2,3]]`); empty if `n` exceeds the length. `chunks(n)`: consecutive pieces of `n`; the last may be shorter. Both give lists of lists, and lists of strings for a str. `n` must be at least 1.
  - `idx(x)`: the first match, or `nil`. A list: index of the element. A str: character index of the substring `x`. A dict: the first key whose value is `x`.
- **Grouping**: `group(f)` (dict `f(x)` to the list of elements with that key) `freq` (dict element to count) `uniq` (list without duplicates, first occurrences in order) `keys` `vals` `items` `get(k)` `set` (to set) `list` (to list). Dict results are in first-seen order and, like all sequence builtins, these accept any iterable.
- **Strings**: `trim` `replace(a, b)` `join(sep)` `starts(prefix)` `ends(suffix)` `upper` `lower` `str` `num`; `ord` (one-character string to its code point) and `chr` (code point to a one-character string).
- **Math**: `abs` `sign` (`-1`, `0` or `1`, an integer) `gcd(a, b)` `lcm(a, b)` (integers, never negative; `reduce(gcd)` folds a list) `pow(b, e, m)` (`b**e % m` for integers without the huge intermediate: `e >= 0`, `m > 0`, result in `[0, m)`) `float` `sqrt` (always a float; negative is an error) `floor` `ceil` `round` (return integers, which pass through unchanged; `round` takes halves away from zero; a float beyond i64 gives a big integer).
- **Combinatorics**: `perms` (all orderings as lists, in positional lexicographic order, so repeated values repeat; at most 11 elements) `combs(k)` (all `k`-element subsets in input order) `cross(ys)` (Cartesian product as pairs, first sequence varying slowest: `[1,2].cross([3,4]) == [[1,3],[1,4],[2,3],[2,4]]`; `zip` pairs by position)
- **Grids**: `ortho(p)` (the 2N orthogonal neighbors of an N-dimensional integer point) `ring(p)` (all 3^N-1 neighbors). In 2D the order is clockwise from up (`[0, -1]`, y grows downward): `ortho` is up, right, down, left; `ring` is up, up-right, right, down-right, down, down-left, left, up-left. Other dimensions: `ortho` goes per axis, `-1` then `+1`; `ring` lists the offsets in lexicographic order (`-1 < 0 < 1`, first coordinate slowest).
- **Output**: `print(x)` writes `x` to stdout (strings raw, other values as literals such as `[1, 2]` or `["a": 1]`, newline-terminated) and returns `nil`; `x.print` ends a chain. All script output goes through it. `dbg(x)` writes `[line N] x` to stderr, with `x` as a literal (strings quoted), and returns `x`; `N` is the line of the call.
- **Higher-order**: `memo(f)` (a function that caches results by its argument list; recursion through the global name hits the cache, and copies of the value share it) `bfs(start, next)` `dijkstra(start, next)` (shortest paths from `start`; nodes are any values, and `next(node)` is called once per reachable node)
  - `bfs`: `next` returns an iterable of neighbor nodes. The result is a dict from every reachable node to its distance in steps, in discovery order (`start` first, at 0).
  - `dijkstra`: `next` returns an iterable of `[node, cost]` pairs, each cost a number of at least 0 (a negative or non-numeric cost is an error). The result is a dict from every reachable node to its minimal total cost, in the order nodes are settled (increasing cost; equal costs in the order they were found). An unreachable node is absent from the dict (`d.get(n)` is `nil`). A `next` result that is not an iterable (or, for `dijkstra`, whose items are not 2-element lists) is an error.

## Errors

Parse and runtime errors stop the script with exit code 1 (output printed before the error is kept). Every error shows what went wrong, where, and when possible why and how to fix it:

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
- Runtime errors inside functions add a short call trace: the calls leading to the error, innermost first, with repeated frames collapsed (`fib (×85)`).
- Parse errors name what was expected and what was found (`expected ')' to close '(' at 2:5, found newline`), and the parser reports one error per statement rather than a cascade.
- Common mistakes get a targeted hint: unknown name (closest existing name or builtin), wrong argument count (the function's parameters), missing dict key (whether the dict has a default; `get`), `.5` literal, `=` vs `==` in a condition.
