## Unreleased — 2026-12-26 — LANG108: the I/O builtins are deleted

`putchar`, `getchar`, `print_i64`, `write_i64`, `input_i64`, `input_more`, `input_str` and the `print_str` op are no longer lowered on the textual, binary or strict typed-scalar paths; an unlowered one is a typed refusal. No `env.BasicRuntime` call or `env.BFRuntime` I/O method is emitted. The strict typed-scalar path therefore has no input. The registry rows answer `Refused`.

