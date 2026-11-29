# board-vm-runtime

No-heap interpreter runtime for Board VM bytecode.

The runtime is board-neutral. Targets such as Uno R4 or ESP32 provide a
descriptor and a HAL implementation; the VM, stack semantics, handle table, and
capability dispatch remain shared.

`RunCursor` lets firmware execute bytecode in bounded slices and resume from the
last instruction pointer. That keeps the interpreter board-neutral while giving
board-specific transports a way to stay responsive during long-running programs.
Each slice enforces its own remaining-instruction counter. The cumulative
`instructions_executed` diagnostic saturates at `u32::MAX`, so a seeded or
long-lived cursor cannot change the work allowed by a slice.
