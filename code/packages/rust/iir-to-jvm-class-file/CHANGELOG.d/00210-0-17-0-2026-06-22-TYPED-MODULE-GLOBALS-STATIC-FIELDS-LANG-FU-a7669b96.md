## [0.17.0] — 2026-06-22 (typed module globals → static fields — LANG-FULL E6 layer 1)

`global_load` / `global_store` were a `LANG32b`-deferred `UnsupportedOp`
rejection. They now lower to JVM **static-field** access, so a function can
read/write a module-level global.

### Added
- **`global_load` / `global_store`** lowering:
  - `collect_global_fields` collects every distinct global name (read or written,
    first-seen order) → a `public static long G_N` field of the generated class.
    Field names are index-based (`G_0`, `G_1`, …) so an arbitrary source
    identifier can never form an invalid or colliding JVM field name. The fields
    are emitted in the class file's new `fields[]` table (`jvm-class-file` 0.2.0).
  - `global_load "g" -> %d` → `getstatic <this>.G_N:J ; lstore`.
  - `global_store "g", %v` → `lload (+ i2l if narrow) ; putstatic <this>.G_N:J`.
  - The name is an `Operand::Str` literal (never a register); a non-string /
    uncollected name is an `InvalidOperand` error.
  - Adds the `PUTSTATIC` (0xB3) opcode (GETSTATIC already existed for the BF tape).
- The class-file **serializer now emits the `fields[]` table** (`fields_count` +
  each `field_info`, with name/descriptor resolved to their CP Utf8 indices that
  `add_fieldref` already registers).

### Verified
- `tests/test_backend.rs`: the lowered class declares `static long G_0` and
  `bump` carries `getstatic`/`putstatic`; and **end-to-end on real `java`** a
  cross-function global program (`compute` seeds `g`; a separate `bump`
  reads/increments/writes it) prints **42**.

