## Unreleased — no quadratic token patterns

### Fixed

`RELATIONSHIP`, radar `CURVE_STATEMENT` and swimlane
`DOTTED_LABEL_EDGE_LINE` took quadratic time on long runs. Each matches the
same text in linear time, checked by `test/linear_time_test.dart`.
