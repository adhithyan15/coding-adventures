## Unreleased — LANG83 A3 — host byte ops: simulator ecall lowering

Lowered to the simulator byte ecalls. An out-of-range write exits with `HOST_OVERFLOW_EXIT_CODE` (3).

