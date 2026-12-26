## 0.11.0 — 2026-06-10 — McCarthy lambda (F7): `lispy_to_exit_code` builtin (LANG77 / W14b)

Adds `lispy_to_exit_code` to `V1_BUILTINS` (→ `call __twig_lispy_to_exit_code`), the
universal program-exit coercion for a polymorphic lambda result (W13b) — mirroring
the `aarch64-backend` change so native McCarthy lambda is uniform across both host
arches. New unit test `lispy_to_exit_code_lowers`.

