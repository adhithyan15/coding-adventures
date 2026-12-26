## Unreleased — #18470 / #18493 — `vm_lisp`: Lisp's value rules for the generic VM

- New module `vm_lisp` and `lower_lisp_for_vm(module)`: what `lisp_semantics`
  does for the tagged-word pipelines, for `vm-core`, whose values carry their
  own kind. It writes, over the five `dyn_*` primitives `vm-core` now lowers:
  TW00 truthiness before every branch on a non-`bool` (`(dyn_tag c | 2) ≠ 3`,
  so `(if 0 1 2)` is 1 and `(if "" 1 2)` is 1), `not` (`= 3`), `number?`,
  `symbol?`, `boolean?`, an inline `list?` walk, and `null?` / `pair?` as
  `dyn_is_nil` / `dyn_is_pair`. Nil literals become `dyn_nil` and symbol
  literals `dyn_symbol "name"`, so neither is an integer on the VM. The dynamic
  division names become registry ops with twig-vm's rounding: `/` and
  `quotient` → `div`, `remainder` → `mod`, `modulo` → `i64_mod_floor`, behind
  the checks twig-vm's `dynval-runtime` makes first: each operand must be an
  integer (`dyn_tag = 0`, else a `type_assert` that fails with a `TypeError` —
  LANG83 has no trap kind for a type error, LANG85 §11.2 Q1); a zero divisor
  traps `Trap.DivZero` for all four (the bare ops gave an untyped
  division-by-zero error); `i64::MIN` by −1 traps `Trap.Overflow` for all four
  (`div` wrapped). A branch on an immediate integer, string or float gets the
  truthiness rule too, so the rule is total (an immediate `#t` / `#f` does
  not need it).
  Expansions keep `source_map` in lockstep, invent `__vm{n}_*` names that skip
  every name the function already uses, and are idempotent. Call it only on a
  Lisp-family module (it rewrites every branch).
- Tests: twelve unit tests on the rewrites' shape (including immediate branch
  conditions, the division guards, source-map
  lockstep, name collisions and a second run changing nothing), and
  `tests/vm_lisp_on_vm.rs`, which lowers frontend-shaped IIR and **runs it on
  `vm-core`** (new dev-dependency): truthiness, `not` and every predicate over
  every kind of value against TW00 stated independently, `list?` on proper and
  improper lists, symbol identity (`'a` ≠ 2^29, `(= 0 #f)` and `(= 0 '())` are
  `#f`), the four division names' signs, and their edges (zero divisor and
  `MIN / -1` trap kinds; a non-integer dividend or divisor of every kind is a
  `TypeError`).

