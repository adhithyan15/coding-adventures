# intel4004-encoder

Pure-Rust Intel 4004 instruction encoder.  Mirror of
`ge225-encoder` / `aarch64-encoder` for the Intel 4004 — the
**world's first commercial microprocessor** (1971).

## What's in it

- Opcode constants for register operations plus RAM addressing and data I/O.
- `HLT_OPCODE = 0x01` / `encode_hlt()`: the halt of the repository's 4004
  simulators (spec 07d). The real 4004 has no HLT.
- `HALT_LOOP = [0x40, 0x00]` (`JUN 0x000`): a self-loop only at ROM address 0;
  anywhere else it restarts the program.
- Capacity consts (`GP_REGISTER_COUNT`, `LDM_MAX`,
  `LDM_MIN_SIGNED`)
- `encode_*` helpers for `LDM`, `LD`, `XCH`, `ADD`, `CLC`, `JUN`, `FIM`, `SRC`, `DCL`,
  main-memory `WRM`/`RDM`, and status-character `WR0..3`/`RD0..3`.

No IR knowledge.  No `jit-core` dependency.

## See also

- [`intel4004-backend`](../intel4004-backend) — Phase 4 of the migration
- [`HISTORICAL-ARCH-BACKEND-MIGRATION.md`](../../../specs/HISTORICAL-ARCH-BACKEND-MIGRATION.md) — phase plan (`iir-to-intel4004`, the deprecated predecessor, was removed once the migration completed)
