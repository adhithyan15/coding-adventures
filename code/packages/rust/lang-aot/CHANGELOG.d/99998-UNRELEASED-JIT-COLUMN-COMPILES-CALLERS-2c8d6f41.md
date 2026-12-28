## Unreleased — 2026-12-26 — the JIT compiles callers too (#23695)

- `op_conformance`'s JIT column requires every function to compile, `main`
  included, with the float-printing exceptions named in `JIT_INTERPRETED`,
  and gains a two-argument call case.
- The Python and JavaScript JIT tests pin that only `main`, which passes
  floats in its calls, stays interpreted; both are renamed to
  `..._run_with_only_main_interpreted_by_the_jit`.
- The Nib ledger's JIT column is regenerated: 281 cells pass compiled (201
  before), 51 are partial (113) and 73 interpreted (91).
- Three of those cells (`audit-static-counter-matrix-style`,
  `audit-static-init-nonzero-in-callee-first-fn` and
  `spec-n6-evaluation-order-01`) moved from interpreted to partial-jit after
  the rest, and the ledger recorded before them was stale: in each, the callee
  returns a `u8` static whose only stores are `Int`, so the result is
  `KIND_INT` and `main` compiles.
- Merging main brought in the Brainfuck conformance harness (#23356), which
  still served `putchar` and `getchar`. Its VM and JIT columns now grant the
  two byte capabilities and its Wasm host imports the two host byte ops. The
  regenerated ledger records six CLR cells (#23323) and one BEAM cell (#21505)
  as passing.
