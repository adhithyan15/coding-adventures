# Changelog

## Unreleased - Nib port I/O built-ins (#22963)

- NIB00 N18: check `port_read(P)`, `port_write(P, v)` and `ram_port_write(P, v)`. The selector must be an in-range integer literal (`nib.E29-port-selector`, new); arity E07, value type `u4` (E08 / E01); the three names cannot be declared (E11 / E12).
- New public `PortBuiltin` and `port_selector`, shared with `nib-iir-compiler`.
- Tests: `tests/ports.rs`.

## Unreleased

- Tests only (NIB00 N1, N5, S8, #21479): `a_comparison_of_u4_or_u8_operands_is_typed_bool`
  pins that every comparison over `u4` or `u8` operands is a `bool` (accepted by
  `let b: bool = ..`, refused by `let r: u4 = ..` with E02), and
  `true_and_false_are_bool_primaries_everywhere` pins `true` / `false` as `bool`
  in a condition, `let`, argument, return, `!!` and `const`. The checker already
  typed both correctly; the failures in #21479 were in the lowering.

- N15 reserved words are scanned for before E28 (`let bool: u4 = lo(1 + 2 & 3);` is E26, as in nib-semantics where it is a parse error).  The other multi-violation orders are unchanged.

- **NIB00 0.3.0 N17 (#21520): the four conversion built-ins and
  `nib.E28-mixed-precedence`**, matching the reference interpreter
  (`nib-semantics`, #21527) row for row.
  - Built-ins (14a): `lo(u8) -> u4`, `hi(u8) -> u4`, `widen(u4) -> u8`,
    `digit(bcd) -> u4`.  They follow the ordinary call rules (E07 arity, E08
    argument type, E01 a literal that does not fit the parameter, E02 a result
    used at the wrong type, E23 a void argument) and are looked up before user
    functions.  They occupy the global function namespace: a `fn`, `const` or
    `static` with one of the names is `nib.E11-duplicate-global`, a parameter,
    `let` or `for` variable with one of the names is `nib.E12-duplicate-local`,
    and the name used as a value or assigned is `nib.E09-unknown-name`.  A
    built-in call is a call, so it is never a constant expression: E24 in a
    `const`/`static` initialiser and E18 in a `for` bound, as for any call.
    Names are case-sensitive (`Lo`, `lo2` are ordinary names).
  - E28 (14b): an operator of the additive (`+ - +% +?`), shift (`<< >>`) or
    bitwise (`& | ^`) level that is a direct, unparenthesised operand of an
    operator of a different one of those levels is refused.  Same-level chains,
    parenthesised operands, unary operands and levels separated by `<`, `==`,
    `&&`, `||` are accepted.  It is decided on the whole tree (initialisers,
    `for` bounds, dead code) after the program-level refusals and before any
    typing, which is the slot nib-semantics gives it, so it wins over a type
    error in the same program.
  - **Parentheses need no parser or grammar change.**  `nib.grammar` already
    gives each level its own rule and puts a parenthesised expression under
    `primary` (`LPAREN expr RPAREN`), so a parenthesised operand is simply an
    operand whose chain of single-child wrapper nodes ends at a `primary`
    instead of at a `shift_expr`/`bitwise_expr`/`add_expr` that holds an
    operator token.  nib-semantics has to record a `parens` flag because its
    own parser builds a flat arena; the grammar tree keeps that fact in its
    shape.
  - **Order change to match nib-semantics:** a `let` or `for` variable that
    clashes with a function name (user or built-in) is now refused AFTER its
    initialiser or bounds are checked, because N7 declares the name at the end
    of its own statement.  `let hi: u4 = (x & 0xF0) >> 4;` (the verbatim 0.2.0
    text of NIB00 Example 2) is therefore `nib.E02-type-mismatch`, as the
    oracle says, not E12.  A reserved word (E26) is still decided first.
  - New `tests/n17.rs` (23 tests): every built-in on its boundary types, every
    misuse row of the N17 table, the namespace rules for all four names, every
    pair of E28 levels in both directions for every operator, the accepted
    shapes, parentheses nested at every depth, and a 200-operand chain.

- **#21481: the checker now refuses every ill-typed program the hostile Nib
  audit found it accepting, each with the NIB00 refusal id at the front of the
  message.**  The checker already checked return types, arity, argument types
  and literal ranges for expressions; what was missing, and is added here, is
  the program-level and statement-level rule families:
  - `nib.E06-missing-return` (N10): a function with a return type must return
    on every path (syntactic rule: a `return`, or an `if`/`else` whose blocks
    both return; a `for` never counts).  `fn main() -> u8 { }` is refused.
  - `nib.E11-duplicate-global` (N7, N11): `fn`, `const` and `static` share one
    namespace, and two `main`s are a duplicate.  One hash-set pass, so 20,000
    copies of a function are refused after the second without any quadratic
    work and without checking 20,000 bodies.
  - `nib.E12-duplicate-local` (N7): real block scopes.  The same name twice in
    one scope (two parameters, a `let` named like a parameter or like the `for`
    variable of its body, two `let`s) is refused; an inner block may still hide
    an outer name, and a local may hide a `const` or `static`.
  - `nib.E13-assign-const`, `nib.E14-assign-loop-var` (N7).
  - `nib.E17-static-ram` (N12, invariant 2): statics over 256 nibbles = 128
    bytes (`u4` 1, `u8` 2, `bcd` 1, `bool` 1).  NIB00 0.3.0 settles the open
    "160 versus 128" question: 128 is the one number, 160 is withdrawn.
  - `nib.E18-for-bound-nonconst` (N8, invariant 5): a `for` bound that
    mentions a parameter, `let`, `for` variable, `static` or a call.
  - `nib.E20-no-main` (covers the empty program) and
    `nib.E21-main-signature` (N11).
  - `nib.E25-not-in-v1` (N13): `while`, and `*`, `/`, `%`, decided on the
    token stream when the program does not parse (`return 2 *;`) and on the
    tree otherwise; `let mut n` as well.  `print(x)` is no longer a built-in:
    it is `nib.E10-unknown-function`.
  - `nib.E27-limit` when the parser's nesting guard fires (a million nested
    parentheses), instead of mislabelling it `nib.E26-syntax` (NIB00 E27).
  - `nib.E26-syntax` for a lexical or syntax error.  `check_source` used the
    panicking `tokenize_nib`, so a stray `$` or a byte-order mark **panicked**;
    it now uses the new non-panicking `try_tokenize_nib` and returns a refusal.
- New `tests/refusals.rs`: a table with a row for every program of the issue
  (and the NIB00 catalogue rows of the same families) asserting a clean refusal
  naming the rule, run under `catch_unwind` so a panic fails the row; positive
  controls (u4 literal 15, `for i: u4 in 0..15`, bcd literal 9, a correctly
  typed call, `main` returning on every branch, 128 `u8` and 256 `u4` statics,
  and so on) that must still be accepted; the 20,000-duplicate flood.
- Not done here, tracked elsewhere or open: recursion and call depth
  (`nib.E15`, `nib.E16`: #21425, #21454); mixed precedence (`nib.E28`); the
  built-in conversions `lo`, `hi`, `widen`, `digit` (N17), so a `fn lo()` is
  not yet refused; the remaining lexical rules of N15 (a BOM, a control byte,
  uppercase `0X`); `nib.E27-limit`.
- Round-3 review fix: a reserved word (`break continue u4 u8 bcd bool`) used
  as the name of a top-level `fn`, `const` or `static` is now
  `nib.E26-syntax` even when nothing refers to it (N15); `fn bool() { }`,
  `const bcd: u8 = 1;` and `static break: u8 = 1;` were accepted.

- Review fixes, each pinned by a unit test: a `const`/`static` initialiser is
  checked for constness BEFORE its type (NIB00 N9), in declaration order, so
  any call (`main()`, `nosuch()`, a void or wrong-arity call) and any name that
  is a `static` or a not-yet-declared `const` is `nib.E24-nonconst-init`
  (never E22, E10, E23, E07 or E02); a name that resolves to nothing at all
  stays `nib.E09-unknown-name`, as N9 says.  `return 300;` in a void function
  is `nib.E05-return-type` (no range check, `E23` for a void call).  A `bool`
  `for` variable is `nib.E19-for-var-type` and its bounds are not checked.
  `break`, `continue` and the type names used as a name are `nib.E26-syntax`
  (N15).  (`*`, `/`, `%` were still accepted at this point; they are refused
  as `nib.E25-not-in-v1` since #21481.)

- Rewrite expression typing to follow NIB00 N1 and N2-N5 (checked against the
  `nib-semantics` reference checker, not depended on): a literal-only operand
  takes its SIBLING's type first, then the position's expected type, then the
  default `u8`; the expected type is no longer pushed into an operator's
  operands.  Fixes valid programs refused as "U8 vs U4" (`if f() + 1 == 2`,
  `1 + f() == 2`, `f() << 1 == 2`, `let b: bool = f() + 200 == 201`), #21503
  (`x == 15 + 1` beside a u4) and #21504 (`x < ~0` beside a u8), and the
  #21502 shapes where the call is the right operand (`x == f() + f()`,
  `4 == f() + 10`, `f() +? 10`).  Every operand of a chain of any length is
  typed (#21519), a comparison has type `bool`, and `while` bodies and
  expression statements are now checked too.
- Calls: arity (E07), argument type (E08), unknown callee (E10), `main()`
  (E22) and a void call used as a value (E23) are refused with the catalogue
  id at the start of the message (`nib.E07-arity: ...`).  `print` stays the
  compiler's one built-in.
- A local (parameter, `let`, `for` variable) that shadows a function name is
  `nib.E12-duplicate-local`.
- New refusals follow from the stricter typing: literal range `nib.E01`,
  operator domains `nib.E03` (`-`, `+%`, bit operators and shifts on `bcd`;
  arithmetic on `bool`), `if`/`while` condition `nib.E04`, `return` type
  `nib.E05`, unknown name `nib.E09`.  Programs that relied on the old laxness
  (`let r: u4 = x == y`, `+%` on `bcd`, a `bool` returned from a `-> u8`
  function) were invalid per NIB00 and their tests were corrected.
- Remaining divergences from the reference checker: `while`, `*`, `/`, `%`
  are accepted (E25); a `return <value>` in a void function is not refused
  (E05); a `for` variable of type `bool` (E19), E15/E16 call-graph limits,
  E24 initialiser checks and `main` signature checks (E20/E21) are not done.
- Fix #21502: a call expression had no type, so `a() - b()` (and any
  arithmetic with a call operand) was left untyped and the lowering fell back
  to the unmasked `i64` hint; a u8 subtraction going below zero gave -10 instead
  of 246 on BEAM/CLR/JIT/JVM/VM/WASM.  The checker now records every function's
  signature, types a call as the callee's declared return type, and infers each
  argument with the parameter type as its expected width.  A binary arithmetic
  node with one typed operand takes that type, and with none takes the context's
  numeric width.
- Type-check `shift_expr` with the same numeric operand and result rules as
  additive and multiplicative expressions.
- Record the type of parenthesized nested expressions, preserving their narrow
  arithmetic hints through chains such as `(1 << 6) >> 1`.

## 0.6.0 — 2026-06-27 — const/static initializer expressions are typed (LANG-FULL N10)

Top-level `const` declarations now seed the module typing environment alongside
`static`s. Const and static initializers are type-checked under their declared
type, so deterministic initializer expressions such as `const N: u8 = 6 * 7;`
and `static counter: u8 = N + 0;` type-check before the compiler folds them.

## 0.5.0 — 2026-06-27 — logical NOT is typed as bool (LANG-FULL N9)

`unary_expr` now recognizes leading `!` and types the expression as `Bool`
instead of transparently passing through the operand type. This lets Nib accept
logical-not conditions and bool bindings such as `if !(1 == 2) { ... }` and
`let b: bool = !false;`.

## 0.4.0 — 2026-06-27 — module-scoped static names type-check across functions (LANG-FULL N8)

Top-level `static NAME: type = literal;` declarations now seed a module-scope
typing environment before functions are checked. Reads and assignments in any
function use the declared static type as context, while parameters and `let`
locals still shadow the static name.

This lets `static counter: u8 = 40; fn bump(step: u8) { counter = counter + step; }`
type-check without treating `counter` as an unknown local, and rejects static
initializers whose literal width does not fit the declared type.

## 0.3.0 — 2026-06-15 — bidirectional typing for E2 narrow-width arithmetic (LANG-FULL E2 / N6)

Adds **bidirectional (top-down) type inference** so that integer literals in a
typed context adopt the declared width, rather than always falling back to the
magnitude heuristic (`≤15 → u4`, else `u8`).

**Why this is required:** `fn main() -> u8 { return 6 * 7; }` — without context,
`6` and `7` are both `u4` (magnitude ≤ 15), so `6 * 7` types as `u4` and the
backend masks it `42 & 0xF = 10` instead of `42`. With bidirectional typing, the
`u8` return type flows down through `mul_expr` to each literal, so `6` and `7`
adopt `u8`, the product is `u8`, and `42 & 0xFF = 42` — correct.

### Changes

- `check_function` now seeds the type environment with every parameter's declared
  type (`extract_params`), and threads the declared return type (`ret_ty`) down
  through `check_block` → `check_stmt`. Previously parameters were un-typed in
  the checker env and every `return`/`assign` expression started unconstrained.
- `infer_expr` gains a new `expected: Option<&NibType>` parameter; it is threaded
  through all recursive calls. For `add_expr` / `mul_expr`, the expected width
  flows to **both** operands (arithmetic preserves width). For `or_expr`,
  `and_expr`, `eq_expr`, `cmp_expr`, `bitwise_expr`, `unary_expr` and transparent
  passthrough nodes, the expected type is forwarded unchanged.
- New `literal_width(value, expected)` free function: an integer literal adopts
  the expected type when the value fits (`0..=15 → U4`, `0..=255 → U8`,
  `0..=9 → Bcd`); otherwise falls back to the magnitude heuristic.
- `check_stmt` now handles `return_stmt` (threads `ret_ty` to the returned
  expression's type inference) and `for_stmt` (loop variable's declared type is
  the context for range bounds and is seeded into the body env; body is walked
  recursively so inner declarations type correctly).
- `check_stmt` handles `if_stmt` (condition typed as `Bool`; each branch block
  walked with a clone of the current env + the enclosing `ret_ty`).
- `extract_params` free function: walks `param_list → param → NAME COLON type`
  in a `fn_decl` and returns `Vec<(String, NibType)>`.
- No public API changes. The `TypeMap` produced by `check_source` now contains
  more annotated nodes (literals, binary expressions inside typed contexts), which
  `nib-iir-compiler` 0.14.0 uses to emit the correct narrow `type_hint`.

## 0.2.0 — 2026-06-13 (LANG-FULL N1)

- Recognise the new `mul_expr` grammar node (`*` / `/`): infers its result type
  with the same numeric-binary rule as `add_expr` (both operands must share a
  numeric type). Without this the multiplicative node would fall through to the
  generic single-child passthrough and skip operand-type checking.

## 0.1.0

- Initial Rust port of the Nib type checker.
