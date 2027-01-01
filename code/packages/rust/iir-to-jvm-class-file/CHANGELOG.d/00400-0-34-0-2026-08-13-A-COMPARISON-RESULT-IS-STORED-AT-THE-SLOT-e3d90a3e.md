## 0.34.0 - 2026-08-13 - a comparison result is stored at the slot's width

A store and a load of one local slot must never disagree about its width, and
the store is the side that knows what it is actually pushing. Four sites did not
hold that: `cmp_*` and the `equal?` / `pair?` / `not` predicate builtins each
left a one-slot `int` on the stack and then `emit_istore`d it unconditionally,
discarding the destination slot's type.

That is correct whenever the slot is `Int` — which `build_type_map`'s comparison
override arranges for a dest whose *producer* is a `cmp_*` (the BA-JVM-1 fix,
which closed the same disagreement from the other end). It is wrong whenever the
slot's type was decided elsewhere, and for the predicates it always is: they
reach the backend as `call_builtin`, never as `cmp_*`, so the override never
sees them.

A Twig `(equal? 'a 'a)` has its result retyped `any` → `i64` by
`concretize_scalar_any_for_jvm` — the entry returns `J` — so the slot is `Long`:

    42: istore 4      <- int, one slot
    44: lload  4      <- long, slots 4/5
    46: lreturn

    VerifyError: Accessing value from uninitialized register pair 4/5

surfacing to the user as the far less helpful `Error: Unable to initialize main
class Main`.

New `emit_bool_result_store` widens with `i2l` when the slot is `Long`, so the
store agrees with every later load by construction, whatever decided the type.

Two follow-ons from security review, which compiled the programs and loaded them
on a real JVM rather than reading the emitter:

* **`not` loaded its argument at a hardcoded `int` width.** Widening only the
  store leaves the invariant half-held, and `not`'s operand is very often
  another predicate's result: `(not (equal? 'a 'a))` stored a long pair and read
  it back with `iload` — `VerifyError: Register 4 contains wrong type`, the same
  symptom from the other direction. It now loads at the operand's width and
  narrows with `l2i` for the `ixor`.
* **The fallback arm was silent.** A 0/1 int has no meaning in a float, double,
  reference or void slot, and falling through to `istore` there would re-create
  exactly the disagreement this helper exists to prevent. It is now a named
  `InvalidOperand` error rather than a quiet mis-store — unreachable today, but
  the point is that a future frontend hint fails here with a name instead of
  several steps later inside the JVM.

Three regression tests pin the shapes, built from the `call_builtin` producer
that actually breaks (a `cmp_*` producer is already covered by the
`build_type_map` override, so a test written that way passes without the fix).


