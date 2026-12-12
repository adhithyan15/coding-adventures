# Board VM IR capability-classifier tables

These TFV files independently enumerate the complete `CallU8` and `CallU16`
operand domains for the public `called_capability(Op) -> Option<u16>` export.
The Python standard-library producer spells the expectation directly: each call
returns its operand as `Some(U16(id))`. It does not import or execute the Rust
crate. The other 17 `Op` constructors are covered by named Warrant examples at
one explicitly written value each; no all-`None` table is used because it cannot
discriminate the registered result-bit fault.

Run `python3 generate.py` to write the tables or `python3 generate.py --check`
to compare committed fixture bytes exactly. This is bounded evidence for the
two call payload domains plus the named examples, not full `Op`, parser, or
validator coverage.
