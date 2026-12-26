## Unreleased - 2026-12-26 - GC and miscellaneous opcode tables

New `GcOp` / `GC_OPS` (prefix `0xFB`, all 31 GC instructions) and `MiscOp` /
`MISC_OPS` (prefix `0xFC`, all 18), each with its sub-opcode, mnemonic and
immediate kinds (#23711). The transcription test covers both in both
directions, and `LACKS_FB` / `LACKS_FC` are gone.
