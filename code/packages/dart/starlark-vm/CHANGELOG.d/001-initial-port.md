# Changelog entry 1: initial starlark-vm port

Port the Starlark runtime values, 21 built-ins, and result type to Dart:
exact Grisu3/Dragon float display (200,600-vector differential clean),
`from_str_radix`/`parse::<f64>`/`as`-cast semantics with a `RangeError`
for the reference's radix panic — 56 tests (26 reference mirrors), 100%
coverage, fuzz-clean.
