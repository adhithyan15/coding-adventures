## 0.9.0 — 2026-06-10 — McCarthy lambda (F7): `lispy_to_exit_code` builtin (LANG77 / W14b)

Adds `lispy_to_exit_code` to `V1_BUILTINS` (→ `BL __twig_lispy_to_exit_code`), the
universal program-exit coercion for a polymorphic lambda result (W13b). This was the
*only* gap for native `LAMBDA` on the tagged-word backend — cross-function `call`
(Twig `fib`), the `any`/`ref<Lispy…>` value model (cons), and the shared arg-boxing +
result-coercion passes were already in place. Native lambda now runs (verified
end-to-end on macOS arm64). New unit test `lispy_to_exit_code_lowers`.

