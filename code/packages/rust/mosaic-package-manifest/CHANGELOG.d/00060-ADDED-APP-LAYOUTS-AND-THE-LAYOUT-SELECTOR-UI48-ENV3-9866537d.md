### Added — `[[app.layouts]]` and the layout selector (UI48 ENV3)

The `layouts` module: `select_variant` (first rule whose axes all hold, or the
default), `effective_layout_rules` (the conventional `compact` / `expanded` /
`touch` rules when a package declares none), and validation of
`[[app.layouts]]` in the order written. New error `InvalidLayoutRule`.

