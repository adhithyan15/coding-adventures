## 0.10.0 — 2026-06-04 — ATOM/EQ predicate + truthy helpers (LANG77 / McCarthy L3b-2c-2)

Adds four `V1_BUILTINS` rows — `lispy_pair_p` (1), `lispy_not` (1),
`lispy_equal` (2), `lispy_truthy` (1), all returning a value → `CALL
__twig_lispy_*`. These back `ATOM` (`not(pair?)`), `EQ` (`equal?`) and the
`COND` truthiness normaliser the `lower_lisp_repr` pass inserts before
`jmp_if_false`. No new opcodes — the generic `call_builtin` dispatch handles
them. New host-independent test: the ATOM/EQ predicate + truthy sequence
lowers and emits the four external relocs.

