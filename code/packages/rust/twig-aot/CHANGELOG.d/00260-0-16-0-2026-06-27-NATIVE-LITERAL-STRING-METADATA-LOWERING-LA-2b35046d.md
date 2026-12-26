## 0.16.0 — 2026-06-27 — native literal string metadata lowering (LANG-FULL E4)

`prepare_module_for_aot` now folds `str_len`, `str_eq`, and literal
`str_concat` metadata over direct string literals before native machine-code
lowering. This lets Twig `(string-length "HELLO")`,
`(string=? "HELLO" "HELLO")`, and
`(string-length (string-append "AB" "CDE"))` run through the native AOT column
without adding rodata string objects or a dynamic string runtime. The existing
`str_const` + `print_str` rewrite still handles literal output, and non-literal
byte-string ops remain deferred.

