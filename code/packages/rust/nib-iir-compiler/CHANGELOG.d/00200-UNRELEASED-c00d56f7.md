## Unreleased

- **`true` and `false` lower in expression position (NIB00 N1, S8, #21479).**
  `compile_primary` used to know only the integer token kinds, so a `true` or
  `false` primary (an `if` condition, a `let` initialiser, a call argument,
  `!!true`, a `return`) fell through to `Unsupported: primary: primary` and every
  backend either refused to compile or failed. A direct `true` / `false` child of
  a `primary` now emits a `bool`-typed `const` with a boolean immediate (`Operand::Bool`, so the VM's tagged `==` sees a real bool, not `Int(1)`), the same type a
  comparison's destination and a `bool` static's initialiser carry. Const
  references (`const T: bool = true;`) already folded and are unchanged. New unit
  test `bool_literals_lower_to_bool_consts`.

- **NIB00 0.3.0 N17 (14a, #21520): the conversion built-ins `lo`, `hi`,
  `widen` and `digit` lower in the IIR with no backend change.**  Each
  is lowered in place to the existing `and`/`shr`/`mov`/`const` ops, never to a
  `call` (they are not call-graph edges, N10, and a target may not need a
  helper routine for them, N12):

  | built-in | IIR |
  |----------|-----|
  | `lo(x)` | `const 0xF`, `and x, c` with the `u4` hint (`x & 0xF`) |
  | `hi(x)` | `const 4`, `shr x, c` with the `u8` hint (`x >> 4`, logical) |
  | `widen(x)` | `mov x` (zero-extension: a conforming `u4` slot is already a masked, non-negative value) |
  | `digit(x)` | `mov x` (a conforming bcd digit 0..9 read as a `u4`; a non-conforming bcd value from `+`/`+?` is #21473 and is not masked here) |

  `hi` carries the operand's width (`u8`) rather than the result's, so a
  backend that narrows operands to the hint width cannot truncate `x` to its
  low nibble before shifting.  `fold_const_binary` and the const folder are
  untouched: a call in an initialiser is refused by the type checker (E24) and
  by the folder's own backstop.  Measured on the nib-conformance ledger: native,
  WASM, JVM, CLR, BEAM and the VM pass every built-in row; `hi` does not compile on
  LLVM (no `shr`, #21477); the JIT did not run these rows as compiled code (#21482).
- `compile_source` now reports `nib.E28-mixed-precedence` and the built-in
  argument errors (E07, E08, E01, E02, E09, E11, E12, E18, E24) through the
  type checker, with their ids at the front of the message.
- New `tests/n17_builtins.rs`: every input of every built-in on the VM (256, 256,
  16 and 10 values) against the arithmetic definition, the lowering shape (no
  `call`, the documented ops and hints), the wasm, JVM, CLR and BEAM validators,
  an unchecked wrong-arity tree (a clean `Unsupported`, not a panic), and the
  refusal ids.  The conformance matrix rows are in `lang-aot`.

- Harden the const folder (`fold_const_binary`) against panics on an unchecked AST (#21539).  Checked Nib cannot reach these cases, but `compile_typed` called directly on an AST that skipped the checker could panic in a debug build.  Now `+`, `-` and `*` use `checked_*` and refuse an i64 overflow; `/` and `%` refuse `i64::MIN` divided or reduced by `-1` (`checked_div` / `checked_rem`), next to the existing zero-divisor refusals; and `<<` and `>>` refuse a negative shift amount.  Each refusal is the folder's existing `Err(String)`, so it reaches the caller as a clean compile error.  Two behaviours are deliberately unchanged: `+%` still wraps (it is the explicit wrapping add), and a shift of 64 or more still folds to 0, because checked Nib can write `x << 64` and it must keep its value.  Every value a checked program can produce is unchanged.  The tests in `src/lib.rs` cover each case, the source-driven ones through `compile_typed` on an empty type table and the rest through `fold_const_binary` directly.

- `compile_source` goes through `nib_type_checker::check_source`, so a lexical error is a `CompileError::Parse` value carrying `nib.E26-syntax` instead of a panic in the lexer, and every refusal reaches the caller with its NIB00 id (#21481).

- Tests (#21481): NIB00 v1 refuses `while`, `*`, `/`, `%` (`nib.E25-not-in-v1`) and `print` (`nib.E10-unknown-function`) in the type checker, so the tests that pinned their lowering now lower an unchecked tree through `compile_typed` (the backstop for an AST that skips the checker), and `v1_excluded_forms_are_refused_by_compile_source` pins that the public entry point refuses the same programs. `const_expression_rejects_calls` gained the `main` NIB00 N11 requires. The lowering code itself is unchanged and is now reachable only through `compile_typed`.

- Test: `const_folder_still_refuses_calls_on_an_unchecked_ast` keeps the
  folder's own "calls are not const-expressions" backstop pinned now that the
  checker refuses calls in initialisers first (E24).

- Fix a silent wrong-value bug in `const`/`static` folding: every literal of an
  initialiser was folded at the DECLARED type, so with `bool` the operands of a
  comparison collapsed to 0/1 before comparing (`const K: bool = 3 == 12;` was
  true, `static s: bool = 200 > 100;` was false, `A == 6` with `A: u8 = 5` was
  true).  Each node now folds at the type the checker recorded for it (NIB00
  N1: two literals compare as `u8`, a const at its declared type) and the
  declared type only applies to the result.  `tests/const_fold_types.rs`
  covers comparisons, `&&`/`||`, `!`, u4 operands and unchanged non-bool
  globals; `tests/chain_typing.rs` pins that the third and later operands of an
  operator chain are typed (#21519), failing on the first-two-operands checker.

- Tests for the stricter type checker: `sibling_typing_gives_every_narrow_op_its_width_hint`
  and `saturating_add_of_a_call_result_clamps_at_the_type_maximum` pin the
  width hint on `f() + 1 == 2`, a call on the right of a comparison, `x == 15 + 1`
  (#21503) and chains (#21519).  `parenthesised_operands_in_every_operator_position_use_both_variables`
  now returns `bool` from the comparison cases (a comparison is a `bool`;
  `-> u8` was `nib.E05-return-type`).  No `*` or `/` in new tests (NIB00 E25).
- Pin the narrow-width wrap contract (#21502, #21512): unit tests assert every
  narrow `add`/`sub`/`mul`/`shl` carries its `u8`/`u4` hint, including
  arithmetic over call results.  `tests/jit_e2e.rs` gains a test that compiles
  every function and runs `main` through `JITCore::execute`, asserting
  `exec_count > 0`, so the compiled (not interpreted) tier is proven to wrap.
  The lowering itself needed no change: the fix is the checker typing calls
  (nib-type-checker) and the JIT constant folder masking (jit-core).
- Fix a silent wrong-result bug: a parenthesised expression over variables
  (`(a + b)`, `a + (b & c)`, `~(a & b)`, `!(x == 4)`) compiled to just its
  first variable, because `compile_primary` resolved a primary through a
  recursive "first NAME token" search.  A primary now only treats a *direct*
  NAME child as a variable reference and otherwise compiles the inner
  expression.  The const-expression folder was audited and is unaffected
  (pinned by a test).
- Fix a silent wrong-result bug: a `for` loop variable shared an IIR slot with
  any outer variable (or enclosing loop counter) of the same name.  Each loop
  now binds its variable to a fresh `_for<N>_<name>` slot for the body and
  restores the outer binding afterwards; both bounds are evaluated in the
  enclosing scope.
- Add lang-aot matrix rows (all eight backend columns) and IIR unit tests for
  both fixes.
- Add source-to-compiled-runtime canaries for all 256 `u4` input pairs for
  wrapping and saturating addition, with independent interpreter/oracle checks.
- Lower Nib `<<` and `>>` expressions to typed IIR `shl` and `shr` operations,
  including constant folding for shift expressions.

