### Fixed — every identifier inside a layout expression resolves (#23011)

`( bobies[i] )`, where the component declares `bodies`, compiled: the
validator read an expression as opaque text. With an interface, every
identifier in an expression must now be `true`, `false`, a slot or an
enclosing `For` binding; `slot:` / `emit:` operands must be declared;
`.name` and a string literal inside `[ … ]` are refused, because no slot
shape or binding has members (UI29 §3.4). Diagnostics name the identifier,
the expression, the prop and the node path, and suggest the nearest name.
Bare-name `UnboundName` messages gain the same suggestion, and the capped
summary now reads "unbound names omitted".

Tests: `tests/expression_names.rs` and `tests/expression_typos.rs`, which
edits every name the three UI95 pilot layouts write. The exhaustive walk
is `--ignored`.
