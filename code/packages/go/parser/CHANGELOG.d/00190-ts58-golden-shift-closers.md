# Regenerate the ts5.8 real-grammar golden for the scan's merged-closer guard

`code/grammars/typescript/ts5.8.grammar`'s type argument scan
(`call_type_arguments_ahead`, `type_scan_level_1..3` and
`type_scan_group_token`) now reads every `>` through a new rule,
`type_scan_close = !RIGHT_SHIFT !UNSIGNED_RIGHT_SHIFT GREATER_THAN`
(#21879 slice B1 follow-up, security review). The Rust engine splits a `>>`
or `>>>` in place when it asks for `>`, and each split and each undo of one
swept its whole memo table, so the scan made `a < b >> c` lists quadratic
and nested `f<a<b>>(` exponential there. This engine never splits, so the
guard changes no tree. The engine is unchanged; `testdata/golden/ts.golden`
was regenerated with `GOLDEN_UPDATE=1 go test -run TestGoldenTypeScript`
because the grammar it reads changed. 1 of 109 lines changed:

- 0 `ok` lines changed, and no line changed between `ok` and `err` or
  between error kinds. No memo-limit or depth-limit line changed.
- `ts_09_error_while/trunc` fails at the same token and position (2:1).
  After `a <`, the lookahead's expected set now also lists `RIGHT_SHIFT`,
  `UNSIGNED_RIGHT_SHIFT` (the two negative lookaheads) and
  `type_scan_close` next to `GREATER_THAN`.
