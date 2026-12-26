# Regenerate the ts5.8 real-grammar golden for the #21879 slice B1 grammar fixes

`code/grammars/typescript/ts5.8.grammar` gained five more forms (#21879 slice
B1): type arguments on calls and `new` (`f<T>(x)`, `new Set<string>()`),
type-literal members separated by `;` or `,` with the last separator optional,
a leading `|` or `&` in unions and intersections, reserved words as property
names (`{ default: 1 }`, `x.new`), and indexed access types (`T[K]`). It also
tries `mapped_type` before `object_type`. The engine is unchanged;
`testdata/golden/ts.golden` was regenerated with
`GOLDEN_UPDATE=1 go test -run TestGoldenTypeScript` because the grammar it
reads changed. 7 of 109 lines changed, all of them error lines.

Before the update a temporary (uncommitted) test parsed every golden case with
the old and the new grammar. The old grammar reproduced all 109 committed
lines. Each changed line was then classified:

- 0 sources that failed before and parse now, 0 that parsed before and fail
  now, 0 real tree differences, and 0 `ok` lines whose hash changed.
- 3 memo-limit lines (`ts_03_control/memo700`, `ts_06_nested/memo700`,
  `ts_07_error_assign/memo50`) still fail with the memo-limit error, at a
  different token: 2:32 to 2:36, 3:7 to 3:4 and 1:5 to 1:3. The grammar now
  tries other rules at some positions (`type_arguments` after a member
  expression, `reserved_word` after a dot, `mapped_type` before
  `object_type`), so a different number of (rule, position) memo entries is
  used by the time the limit is reached.
- 4 `trunc` lines (`ts_07_error_assign`, `ts_08_error_arrow`,
  `ts_09_error_while`, `ts_10_error_class`) fail with the same kind, at the
  same token and position. Only the expected set in the message changed. It
  gains `type_arguments` (ts_07, ts_08), or the leading `PIPE` and `AMPERSAND`
  of a union or intersection (ts_10), or, in ts_09, the starts of a type,
  because after `a <` the parser now also tries a type argument list. Some
  items are listed in a new order; none is dropped.
