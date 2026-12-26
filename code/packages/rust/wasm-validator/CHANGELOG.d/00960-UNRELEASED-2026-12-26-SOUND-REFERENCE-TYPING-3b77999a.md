## Unreleased - 2026-12-26 - references are type-checked against the lattice (#23709)

- **Soundness:** `Unknown` is gone. The only bottom type is the one unreachable
  code pops from its polymorphic stack; values that dead code pushes keep their
  types. `ref.null eq; i32.add` and friends are now rejected.
- Every `0xFB` instruction pops and pushes its specification types, and an
  unknown sub-opcode is an error.
- Checks reading of unset non-defaultable locals, `try_table` catch clause
  types, `table.copy`/`table.init` element types, and every concrete type
  index in the module.
- `ref.null $t` is a function, struct or array reference according to the type
  section, and a block type index is read with `u32::try_from`.
