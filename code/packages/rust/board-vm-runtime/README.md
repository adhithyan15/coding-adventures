# board-vm-runtime

No-heap interpreter runtime for Board VM bytecode.

The runtime is board-neutral. Targets such as Uno R4 or ESP32 provide a
descriptor and a HAL implementation; the VM, stack semantics, handle table, and
capability dispatch remain shared.

`RunCursor` lets firmware execute bytecode in bounded slices and resume from the
last instruction pointer. That keeps the interpreter board-neutral while giving
board-specific transports a way to stay responsive during long-running programs.

A firmware loop that must keep reading its transport uses timed slices:

```rust
let limits = SliceLimits {
    instructions: 2_048,               // at most this many in one slice
    wall_ms: 10,                       // checked after a call that may wait
    poll_interval_ms: 10,              // a longer sleep is paid in pieces
    stuck_clock_instructions: 131_250, // this many without a tick is a fault
};
let report = runtime.run_module_timed_slice(&module, &mut cursor, &limits, false)?;
```

`BudgetExceeded` then means the slice paused; nothing is released and the same
cursor resumes it. The caller owns the run's total budget: when
`instructions_executed` has reached it and `cursor.sleep_owed()` is false, the
run is over and the caller releases it. A clock that stops moving ends the run
with `ClockStuck`. BVM27 2.2 has the rules and what is still open.

The tests of these rules have their own negative controls: a script breaks
the clock accounting one way at a time, in a scratch copy, and requires a
test to fail each time. It is run by hand, from `code/packages/rust`:

```sh
python3 ../../scripts/check_board_vm_timed_mutants.py --check
```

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

## The fast form (BVM25)

[BVM25](../../../specs/BVM25-fast-form-for-the-live-interpreter.md) gives a
loop a second form: a validated module is translated once into 32-bit words
that run without tags, stack pointer or operand decoding.
`Runtime::run_module_fast_slice` runs such an image, and runs the stack
interpreter whenever the fast form cannot do the run exactly. `run_module_fast_timed_slice` is the
timed entry. No board crate enables it yet.

| Feature | Adds |
| --- | --- |
| `fast-form` | type pass, translator, image check, replay, the loop |
| `fast-test-hooks` | ways past the image check, for containment tests; a compile error on a `target_os = "none"` build |

The board lends a `fast::FastForm` (the image cache and the frame) and
translates a program when it commits it. The runtime keeps the paused run's
cursor, so starting any run or releasing anything ends it. Each entry names
the program (`ProgramId`: slot and upload generation), and an image of any
other program is not run. `ran_in()` says which loop the last entry used.

```rust,ignore
use board_vm_runtime::fast::{form_of, Port, Workspace, MAX_CODE_WORDS};

let mut words = [0u32; MAX_CODE_WORDS];
let mut workspace = Workspace::new();
match form_of(&module, capabilities, Port::for_max_stack(16, 20), &mut words, &mut workspace) {
    Ok(info) => println!("{} words", info.words),
    Err(reason) => println!("stack interpreter: {reason:?}"),
}
```

Checks, from `code/packages/rust`:

```text
cargo test --release -p board-vm-runtime --features fast-test-hooks \
  --test fast16 --test fast32                     # the suite at both ports
cargo test -p board-vm-eject                      # the same cases against ejected C
python3 ../../scripts/check_board_vm_fast_mutants.py --check
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER="node $PWD/../../scripts/run_board_vm_wasm_test.cjs" \
  cargo test --release --target wasm32-unknown-unknown -p board-vm-runtime \
    --features fast-test-hooks --test fast16 --test fast32
```

`fast16.rs` and `fast32.rs` compile the suite in `tests/fast_suite/` at
`MAX_STACK` 16 and 32.

Not covered: any board, and timing. Miri is not needed while the crate has no
`unsafe`. The mutant script and the wasm32 run are run by hand; only the
`cargo test` lines are in a `BUILD` file.

