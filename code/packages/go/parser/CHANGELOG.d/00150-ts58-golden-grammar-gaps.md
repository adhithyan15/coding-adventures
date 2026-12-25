# Regenerate the ts5.8 real-grammar golden for the #21879 grammar fixes

`code/grammars/typescript/ts5.8.grammar` gained six fixes (#21879): type
operators before `type_reference`, the `extends` form of `conditional_type`
first, type-only import/export specifiers, a trailing comma in
`typed_parameter_list`, `super(...)` calls and `as const` / `as` chains. The
engine is unchanged; `testdata/golden/ts.golden` was regenerated with
`GOLDEN_UPDATE=1 go test -run TestGoldenTypeScript` because the grammar it
reads changed. 17 of 109 lines changed. Before the update a temporary test
parsed every golden case with the old and the new grammar, checked that the
old grammar reproduced every committed line, and classified each change:

- 0 sources that failed before and parse now, and 0 real tree differences.
- 14 `ok` lines (`ts_01_basic`, `ts_02_class`, `ts_04_types`,
  `ts_10_error_class` under default, memo700, noeof and, for two of them,
  depth40) keep their node and token counts, but their hashes change. With
  shared children expanded and node positions left out, the old and new
  trees are identical: same rules, children and tokens. Walking both trees
  side by side, every node whose position differs has the zero position on
  one side (2-10 nodes per line), never two different real positions. A memo
  hit is a fresh node with zero `StartLine`/`EndLine` (see "MEMO HITS ARE
  DISTINCT NODES" in `compiled.go`), and the new order replays rules such as
  `union_type` (the fallback alternative of `conditional_type`) from the
  memo where the old order parsed them first.
- 3 `trunc` error lines fail at the same token and position. In two of them
  the expected set gains `"extends"` (the extends form of `conditional_type`
  is now tried at that point); in the third the same 47 expected items are
  listed in the new `primary_type` order.
