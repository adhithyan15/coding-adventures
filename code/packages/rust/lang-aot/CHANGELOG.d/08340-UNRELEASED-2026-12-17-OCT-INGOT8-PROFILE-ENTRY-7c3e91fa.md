## Unreleased — Oct profile entry point (ING07 I8-07)

Adds `compile_oct_source_to_iir_with_profile` and re-exports `OctProfile` so
callers can lower Oct for the Ingot-8 profile (every 8008 intrinsic becomes an
`ingot8_*` `call_builtin`; recursion, call nesting over 7 and hostile sources
are refused as `FrontendError`). `compile_source_to_iir(Language::Oct, ..)` is
unchanged and is the host profile. The F1 test
`oct_8008_intrinsic_reports_frontend_error` now covers both profiles; new tests
pin host `out` as `print_i64` and the full Ingot-8 builtin list. No backend
compiles the `ingot8_*` builtins yet (later slice).
