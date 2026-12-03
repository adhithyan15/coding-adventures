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

The `tests/validation.rs` integration suite checks public runtime error paths
and finite input boundaries independently of the decoder/runtime implementation.
Its current scoped LLVM coverage run exercised 835 of 989 lines in
`src/lib.rs` (84.43%); this line metric is not a proof over all bytecode inputs.
The finite opcode, operand-truncation, GPIO-mode, byte-buffer, cursor, handle,
and HAL-refusal domains are described in `../../../specs/BVM03-board-vm-rust-runtime.md`.
Fuzzing remains deferred.

Branch offsets use checked arithmetic from the instruction pointer after each
branch. `run_module` and `run_module_slice` validate branch targets before
execution so the runtime follows the same boundary and end-of-code rules as the
IR validator.
