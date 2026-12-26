## Unreleased — 2026-12-26 — LANG108: `.` and `,` are host byte ops

- `.` emits `host_write_byte` and `,` emits `host_read_byte 0`; the
  `putchar`/`getchar` builtins and the end-of-input clamp are gone.
- The VM runner grants bounded byte streams; the JIT backend takes the host ops.
- The binary CIL path lowers no host op, so it now refuses I/O programs.

