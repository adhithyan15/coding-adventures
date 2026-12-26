## Unreleased — 2026-12-26 — the JIT compiles callers too (#23695)

- `op_conformance`'s JIT column requires every function to compile, `main`
  included, with the float-printing exceptions named in `JIT_INTERPRETED`,
  and gains a two-argument call case.
- The Python and JavaScript JIT tests pin that only `main`, which passes
  floats in its calls, stays interpreted; both are renamed to
  `..._run_with_only_main_interpreted_by_the_jit`.
- The Nib ledger's JIT column is regenerated: 281 cells pass compiled (201
  before), 48 are partial (113) and 76 interpreted (91).
