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

Each slice enforces its own instruction budget, at check points instead of
before every instruction: at slice entry, after every taken jump with a
negative offset, which is the only way a program can repeat itself, and when
a capability call that may have waited returns (every capability but the four
`gpio` operations and `time.now_ms`). With `L` the code length in bytes, a
slice with budget `b >= 1` executes at most `b - 1 + L` instructions (and
none when `b` is 0) and makes at most one waiting call after its budget is
reached, and one call sleeps at most 65.535 seconds: the two DNS
capabilities that retry are refused, before any socket is opened, when their
arguments ask for more than 8 exchanges or more than 65.535 seconds of
backoff in total. Everything else a call waits for is one HAL call whose
timeout the board owns (BVM03 lists them). A program that loops for ever
always ends in `BudgetExceeded`;
straight-line code that only computes is not interrupted. A caller that
grants a run `b` instructions has therefore granted up to `b - 1 + L`: a fuel
limit is rounded up to a check point.
The reported `instructions_executed` is still the exact count. BVM03,
"Instruction Budget", has the rule, the proof and the measurements.

```rust
// NOP, NOP, JUMP back to the start: a lap of 3 instructions, for ever.
let code = [0x01, 0x01, 0x30, 0xFC];
let report = runtime.run_code(&code, 7).unwrap();
assert_eq!(report.status, RunStatus::BudgetExceeded);
// Laps end at 3, 6 and 9 instructions; 9 is the first that reaches 7.
assert_eq!(report.instructions_executed, 9);
```

The cumulative `instructions_executed` diagnostic saturates at `u32::MAX`, so
a seeded or long-lived cursor cannot change the work allowed by a slice.

The cargo feature `meter-in-memory` compiles the budget meter a second way
with identical behaviour. Which is faster depends on the CPU (measured: the
feature on Xtensa LX6, the default on Cortex-M0+ and Cortex-M4), so a board
crate measures and chooses.

Successful typed handle closes revoke all exact copies left on the active VM
stack before the slot can be reused. A failed HAL close leaves those aliases
and the owned slot available for retry. Handle generations remain eight-bit;
the runtime does not promise globally unique numeric values for copies retained
outside the active stack.

Which types each instruction and capability accepts, what it pushes and how
it faults is written down in `board_vm_ir::signature` (BVM25, "One signature
table"). The interpreter is not generated from it; `src/signature_tests.rs`
drives every row through the dispatch loop, including each fault with the
number of operands it leaves popped, and a compile-time assertion keeps the
"returns at once" list equal to the table's.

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
