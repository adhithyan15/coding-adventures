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

Each slice enforces its own remaining-instruction counter. The cumulative
`instructions_executed` diagnostic saturates at `u32::MAX`, so a seeded or
long-lived cursor cannot change the work allowed by a slice.

Successful typed handle closes revoke all exact copies left on the active VM
stack before the slot can be reused. A failed HAL close leaves those aliases
and the owned slot available for retry. Handle generations remain eight-bit;
the runtime does not promise globally unique numeric values for copies retained
outside the active stack.

The `tests/validation.rs` integration suite checks public runtime error paths
and finite input boundaries independently of the decoder/runtime implementation.
The scoped LLVM coverage run exercised 839 of 993 lines in `src/lib.rs`; this
line metric is not a proof over all bytecode inputs.
The finite opcode, operand-truncation, GPIO-mode, byte-buffer, cursor, handle,
and HAL-refusal domains are described in `../../../specs/BVM03-board-vm-rust-runtime.md`.
Fuzzing remains deferred.

Branch offsets use checked arithmetic from the instruction pointer after each
branch. `run_module` and `run_module_slice` validate branch targets, including
instruction boundaries, before execution. Raw `run_code` and `run_code_slice`
reject executed targets outside the slice, but leave complete instruction
boundary validation to the module APIs.
