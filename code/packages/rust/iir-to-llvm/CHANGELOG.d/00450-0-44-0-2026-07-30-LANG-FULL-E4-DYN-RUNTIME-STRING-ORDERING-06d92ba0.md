## 0.44.0 - 2026-07-30 - LANG-FULL E4-dyn runtime string ordering

`str_cmp` now mirrors the established runtime `str_eq` path. Literal pairs still
fold to `-1`/`0`/`1`, but a parameter, procedure result, or branch-selected local
now lowers to `@__twig_str_cmp(i64, i64)`. Literal operands mixed with a runtime
handle are converted with `ptrtoint`, so both arguments follow the same
length-prefixed-string ABI. The same mixed-handle conversion now covers runtime
`str_concat`, which ALGOL's snapshot-copy lowering uses with an empty literal
suffix; without it LLVM emitted invalid `i64 @__twig_str_N` call arguments.
Focused backend tests lock in both runtime calls and their on-demand declarations.

