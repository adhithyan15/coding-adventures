# Regenerate the ts5.8 real-grammar golden for the reordered assignment_expression

`code/grammars/typescript/ts5.8.grammar` now lists the assignment form of
`assignment_expression` first and `conditional_expression` last (#22207). The
engine is unchanged; `testdata/golden/ts.golden` was regenerated with
`GOLDEN_UPDATE=1 go test -run TestGoldenTypeScript` because the grammar it
reads changed.

- `ts_07_error_assign`, `ts_08_error_arrow`, `ts_09_error_while` and
  `ts_10_error_class` contain an assignment or an arrow and now parse
  (`ok`) instead of failing at `=` or `=>`. They keep their names.
- Error messages list expected tokens in the new alternative order, and the
  depth and memo limits fire at different places.
- `ok` lines for sources that parsed before keep their node and token counts,
  but their hashes change. A temporary test parsed every golden source with
  the old and the new grammar and printed both trees: rule names, children
  and tokens are identical. What differs is positions: a memo hit is a fresh
  node with zero `StartLine`/`EndLine` (see "MEMO HITS ARE DISTINCT NODES" in
  `compiled.go`), and the new order replays `conditional_expression` and
  `left_hand_side_expression` from the memo where the old order parsed them.
