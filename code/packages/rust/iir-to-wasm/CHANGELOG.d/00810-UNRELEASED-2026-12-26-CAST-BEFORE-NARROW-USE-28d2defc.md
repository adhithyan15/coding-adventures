## Unreleased - 2026-12-26 - cast anyref before narrowing uses (#23709)

- `struct.get`, `struct.set` and `i31.get_s` are now preceded by `ref.cast`.
  Without it the module is invalid: the operand is `anyref`.
