# board-vm-runtime

No-heap interpreter runtime for Board VM bytecode.

The runtime is board-neutral. Targets such as Uno R4 or ESP32 provide a
descriptor and a HAL implementation; the VM, stack semantics, handle table, and
capability dispatch remain shared.

`RunCursor` lets firmware execute bytecode in bounded slices and resume from the
last instruction pointer. That keeps the interpreter board-neutral while giving
board-specific transports a way to stay responsive during long-running programs.

`reset_vm()` returns an error if an owned GPIO or TCP/UDP socket cannot be
closed. The runtime retains failed tokens for retry and blocks bytecode until a
later reset releases them. The temporary UDP socket used by DNS exchange follows
the same rule. I2C, SPI, UART, and CAN opens currently carry borrowed bus IDs and
have no close hook, so reset does not claim to release those bus identifiers.
Because portable handle indices and open counts are `u8`, the usable table is
capped at 255 entries even when a larger const-generic array is supplied.
