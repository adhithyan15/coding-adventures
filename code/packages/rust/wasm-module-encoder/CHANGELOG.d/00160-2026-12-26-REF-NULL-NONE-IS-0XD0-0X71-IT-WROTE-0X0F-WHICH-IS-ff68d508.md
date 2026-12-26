- 2026-12-26: `ref.null none` is `0xD0 0x71` (it wrote `0x0F`, which is type
  index 15, not a heap type), and `ref.test` immediates are `s33`, so type
  index 64 is `C0 00` (#23661).

