### Fixed — list story fixtures render as JS arrays in the slot table (#15428)

`js_literal_for_fixture` turns a list fixture into an escaped array literal
for the slot table's `fallback:`. A shape that does not match the slot keeps
the generated `[]`.

