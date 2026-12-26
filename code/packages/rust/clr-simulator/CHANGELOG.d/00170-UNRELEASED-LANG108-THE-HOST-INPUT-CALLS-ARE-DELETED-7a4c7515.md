## Unreleased — 2026-12-26 — LANG108: the host input calls are deleted

The `input_i64`, `input_more` and `input_str` MemberRef host calls, `set_input` and the `BASIC_INPUT_*_TOKEN` constants are removed: nothing emits them. Every MemberRef call now panics as an unsupported token table. The string-handle arena and `string_bytes` remain.

