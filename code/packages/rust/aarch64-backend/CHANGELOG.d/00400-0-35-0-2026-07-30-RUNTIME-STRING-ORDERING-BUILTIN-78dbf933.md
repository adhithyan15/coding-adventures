## 0.35.0 - 2026-07-30 - runtime string ordering builtin

Register `str_cmp` as a two-argument, i64-returning `V1_BUILTINS` helper. The
generic AArch64 call path now resolves it to `__twig_str_cmp`, whose runtime ABI
returns the shared lexical `-1`/`0`/`1` result.

