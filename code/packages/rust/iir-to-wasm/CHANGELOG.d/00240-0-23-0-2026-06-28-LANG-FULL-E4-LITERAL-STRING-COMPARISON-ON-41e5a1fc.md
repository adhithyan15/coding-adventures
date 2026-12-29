## [0.23.0] — 2026-06-28 (LANG-FULL E4 — literal string comparison on WASM)

The WASM backend now accepts and lowers literal-only `str_cmp`, materialising
`-1`, `0`, or `1` as an `i64.const`/`i32.const` from literal byte metadata.

