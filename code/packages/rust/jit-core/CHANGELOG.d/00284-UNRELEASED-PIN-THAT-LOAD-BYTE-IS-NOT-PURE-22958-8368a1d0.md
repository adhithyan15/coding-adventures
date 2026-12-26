## Unreleased — pin that `load_byte` is not pure (#22958)

- `is_pure_side_effect_ops` now asserts that `load_byte` survives dead-code
  elimination.
