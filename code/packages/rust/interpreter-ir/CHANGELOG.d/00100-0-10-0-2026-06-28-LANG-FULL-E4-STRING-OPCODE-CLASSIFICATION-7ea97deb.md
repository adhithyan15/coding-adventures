## [0.10.0] — 2026-06-28 (LANG-FULL E4 — string opcode classification truth-up)

The shared opcode taxonomy now covers the full E4 string surface that later
backend/frontend slices have already implemented and matrix-proven:

- `is_string_op(op)` recognises `str_slice` and `str_cmp` in addition to the
  original literal/length/index/concat/equality/output ops.
- `str_slice` and `str_cmp` are value-producing, so generic passes no longer
  miss them when scanning for destination-producing string work.
- `str_slice` is marked allocating, matching the immutable string contract: it
  produces a fresh string value just like `str_concat`.

