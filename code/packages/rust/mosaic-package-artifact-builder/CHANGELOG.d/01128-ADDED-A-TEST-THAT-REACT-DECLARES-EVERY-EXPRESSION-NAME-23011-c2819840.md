### Added — a test that React declares every name an expression may read (#23011)

`tests/expression_names_are_bound.rs` compiles each spelling of a slot and
a loop binding (kebab, camelCase, capitalised) and, wherever the layout
compiler accepts it, requires every identifier of the expression to be a
prop or `.map` parameter of the emitted component.
