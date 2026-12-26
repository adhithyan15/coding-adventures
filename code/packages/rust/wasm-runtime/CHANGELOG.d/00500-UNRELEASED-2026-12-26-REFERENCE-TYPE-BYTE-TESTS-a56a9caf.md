## Unreleased - 2026-12-26 - reference types checked byte for byte against V8 (#23709)

- New `tests/ref_types_v8.rs`: 68 hand-written modules. Node 22 (V8) agrees on
  67; it accepts the over-long abstract heap type `D0 EE 7F`, which the
  specification grammar does not.
- Exported non-null and `nofunc` function-reference globals are resolved as
  function references.
