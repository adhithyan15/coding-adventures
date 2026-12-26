### `explain` fails closed

- `NoneFound` is now returned only when the whole structure was analysed.
  Fixed: large counts were cut to three copies; refused constructs were
  dropped from the analysed tree; two ways to match nothing inside a loop were
  missed; rescans behind an overlapping prefix or a failing test were missed.
- `Exposure::Polynomial` has `at_least`, for degrees read from a shortened
  count.
- `UNICODE_VERSION` (16.0) and the `SFX-RX-UNICODE-VERSION` finding.
- Printing a `Rejection` shows 20 diagnostics and counts the rest.
- Rust dialect: groups under `{0}` are counted as `regex` counts them.
- A built-in table is charged to the parser once, so `explain` analyses
  patterns the engine's set-range budget still refuses to compile.
