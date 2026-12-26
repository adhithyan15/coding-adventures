## 0.20.0 — 2026-07-01 — BA-pow `f64_pow` + LANG-STR-RT `str_eq` builtin

**LANG-STR-RT `str_eq`**: Added `BuiltinSig { name: "str_eq", n_args: 2,
returns: true }` to `V1_BUILTINS`.  Matches the aarch64-backend addition —
the callee is `__twig_str_eq` in `twig_runtime.c`.

**BA-pow `f64_pow` (LANG-FULL)**: Loads base into xmm0 via
`load_fp_operand(Rax)`, loads exponent into xmm1 via `load_fp_operand(Rcx)`,
emits `call_rel32("pow", PltRel32)` (System V: xmm0=base, xmm1=exp, result in
xmm0), and stores xmm0 to the dest stack slot.
