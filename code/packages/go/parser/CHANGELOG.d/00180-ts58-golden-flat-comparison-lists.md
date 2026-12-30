# Regenerate the ts5.8 real-grammar golden for the fast-fail type argument check

`code/grammars/typescript/ts5.8.grammar` now puts a lookahead,
`&call_type_arguments_ahead`, in front of every type argument list in an
expression (#21879 slice B1 follow-up). Slice B1 let each `a < b` in a flat
list such as `f(a < b, a < b, ...)` start a type argument list that nested
inside the one before, so the rule depth grew with the length of the list.
The lookahead reads the tokens after `<` without nesting on each `<` (up to
four `<`...`>` levels) and needs a `>` followed by `(`, so a comparison is
ruled out early and at constant depth. The engine is unchanged;
`testdata/golden/ts.golden` was regenerated with
`GOLDEN_UPDATE=1 go test -run TestGoldenTypeScript` because the grammar it
reads changed. 3 of 109 lines changed, all of them `trunc` error lines:

- 0 `ok` lines changed, and no line changed between `ok` and `err` or
  between error kinds. No memo-limit or depth-limit line changed.
- `ts_07_error_assign/trunc` and `ts_08_error_arrow/trunc` fail at the same
  token and position (1:1). In the expected set, `type_arguments` is
  replaced by `call_type_arguments_ahead`, the rule now tried first.
- `ts_09_error_while/trunc` fails at the same token and position (2:1). After
  `a <` the parser now tries the lookahead before a type argument list, and
  the lookahead fails there, so the expected set lists the lookahead's
  tokens (`COMMA`, `DOT`, `GREATER_THAN`, `type_scan_token`, ...) in place
  of the starts of a type (`"keyof"`, `type_reference`, `union_type`, ...).
