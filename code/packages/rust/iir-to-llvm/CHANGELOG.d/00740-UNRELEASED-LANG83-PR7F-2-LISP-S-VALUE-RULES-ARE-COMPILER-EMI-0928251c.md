## Unreleased — LANG83 PR7f-2 — Lisp's value rules are compiler-emitted IIR

- `DYN_BUILTINS` drops `dyn_equal`, `dyn_not`, `dyn_truthy` and `dyn_to_exit_code` (now compiler-emitted IIR: inline truthiness and `not`, module functions `@__lisp_equal` / `@__lisp_exit_code`).

