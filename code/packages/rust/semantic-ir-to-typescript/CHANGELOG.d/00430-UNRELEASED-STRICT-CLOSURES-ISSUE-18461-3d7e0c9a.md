## Unreleased — Strict closures (issue #18461)

The `lambda` marker (SIR10, `BuiltinCall("lambda", [MakeClosure])`) used to
emit its inner closure unchanged, so a Ruby lambda or Twig closure called
with the wrong number of arguments silently got `undefined` (or dropped the
extra one) — the "strict-lambda enforcement" cut-line in
`code/specs/sir-runtime.md`.  The closure now carries an inline check that
throws `TypeError("arity mismatch: closure expects N argument(s), got M")`,
identical to the JavaScript backend's.  It is inline rather than in
`@coding-adventures/sir-runtime-core`, so it holds with any published
runtime version.  `tests/twig_pairs_and_closures.rs` runs the #18460/#18461
Twig programs under `node` against an inline runtime stub.

