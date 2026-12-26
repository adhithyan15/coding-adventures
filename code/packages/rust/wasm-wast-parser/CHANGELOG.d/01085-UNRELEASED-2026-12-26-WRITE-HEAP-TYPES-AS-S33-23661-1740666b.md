## Unreleased - 2026-12-26 - write heap types as s33 (#23661)

`ref.null $t` emits `0xD0` plus the `s33` index (it wrongly added `0x63`);
`ref.test`, `ref.cast` and `br_on_cast` immediates are `s33`.

