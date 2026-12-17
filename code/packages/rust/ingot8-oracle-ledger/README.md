# ingot8-oracle-ledger

The **oracle ledger** of Ingot-8 (slice I8-01 of
[`ING07-ingot-8.md`](../../../specs/ING07-ingot-8.md)). Ingot-8 is defined as "compatible with
the two 8008 oracles", and those oracles surprise: `OUT p` assembles to a different instruction,
`RET` has three encodings, the opcode map has holes, the stack is a shift register. Section 3.4
of the spec lists the surprises as findings F1 to F18. This crate turns findings **F4 and F7 to
F13** into tests that run on **both** oracles and fail if **either** oracle changes its behaviour for these findings. Broader drift is the job
of slice I8-01b, the oracle differential fuzz (#21798).

It sits beside the oracles, not in them: `intel8008-simulator` and `intel8008-gatelevel` are
not edited (ING00 section 8). The crate is test-only apart from a tiny harness library.

## What "observed" means

Every test is named `observed_fNN_...` and records **today's behaviour, bug included**. A test
that pins `OUT 3` assembling to `MVI B,imm` is not saying that is right; it is saying that is
what happens, so a later fix is a deliberate act: fix the oracle, update section 3.4 and the
test together, say why in the commit. The evidence rung is `tested`, not more.

## The ledger

| Finding | File | Pinned |
|---|---|---|
| F4  | `tests/f04_out_encoding.rs` | **fixed (I8-06a)**: the assembler encodes only `OUT 17`/`OUT 21` and refuses other ports. Oracle side, unchanged: the 24 `p << 1` bytes decode as `INR`, `RLC`, `MVI`, `OUT 17`, `OUT 21` or undefined; only 17 and 21 write a latch |
| F7  | `tests/f07_return_halt_encodings.rs` | **fixed (I8-06a)**: `RET` is `0x3F` in the encoder, the assembler and both oracles (`0x07` is RTC, `0x03` is RFC on the oracles); `HLT` is `0x76` or `0xFF` |
| F8  | `tests/f08_opcode_map.rs` | 193 defined, 63 undefined (literal list), 37 `MOV` bytes (literal list), length histogram, `0x79`/`0x7C`/`0x7E` |
| F9  | `tests/f09_conditional_return_aliases.rs` | 15 conditional return bytes plus `0x3F`; `DDD & 3` rule over 160 cases; alias pairs |
| F10 | `tests/f10_port_decoding.rs` | 8 `IN`, 4 `OUT`; 8 input and 24 output latches with checked bounds |
| F11 | `tests/f11_reset_state.rs` | `reset()` zeroes the CPU, keeps memory and input latches, parity false; `run()` clears memory |
| F12 | `tests/f12_rotating_stack.rs` | `CAL` loses entry 7, `RET` writes 0 into it, depth saturates, underflow still shifts |
| F13 | `tests/f13_page_end.rs` | `TruncatedInstruction` across `0x3FFF`; 14-bit PC wrap; 14-bit jump targets |

## The differential fuzz (slice I8-01b)

`tests/differential_fuzz.rs` (with the harness in `src/fuzz.rs`) runs **all 256 first bytes** on
both oracles from **randomised starting states** and compares everything either oracle can
show: the `Ok`/`Err` kind and the whole `Trace`, all eight register slots, the flags, all
eight stack words, the depth, `halted`, the PC, all 16 384 memory bytes and all 8 + 24 port
latches. Evidence: **exhaustive over the first byte, sampled over the state** (a clean run is
"no difference in these states", not "no difference").

* **States.** Neither oracle has setters, so each state is built by a scaffold of real
  instructions (`JMP`, `CAL` x k, `RET` x r, `OUT 17`/`OUT 21`, `ORI`, `RLC`, `MVI`, `JMP P`)
  run on both machines, then verified against the plan before anything is compared. Random:
  registers, flags (uniform over the five reachable `Z S P` triples times `CY`, so `Z = 1` is one state in five), a drawn stack depth and words
  (k up to 9 so the shift register overflows), `H:L`,
  48 scattered memory bytes plus the byte `M` reads, 8 input latches, output latches 17 and 21
  (the only writable ones, F4/F10), the PC, and two operand bytes per case (biased towards
  the boundary values and the accumulator, like the registers).
* **Forced corners (102 states, each run for all 256 bytes, seeds independent of
  `FUZZ_STATES`).** Random draws cover the state space only by chance; coverage is *asserted*
  and comes from the corners: depth 0, depth 6, depth 7 and overflowed-by-nine-calls, each
  crossed with the ten reachable flag states at a PC where 3-byte instructions are not
  truncated (40); depths 1 to 5 with four flag states each (20); each page-end PC
  `0x3FFC..=0x3FFF` times all ten flag states (40); `H` with bits 7:6 set; halted.
* **Size.** 8 random + 102 corner states = 110 states x 256 bytes = **28 160 cases**, see the
  timing in the CHANGELOG. `FUZZ_STATES=n` runs `n` random states instead; `0` is allowed (the
  corners alone satisfy every coverage assertion), a non-number or more than 100 000 is an error.
* **Deterministic and replayable.** SplitMix64 (`fuzz::SplitMix64`, checked against its
  published outputs), fixed run seed `0x1D60_8008_F022_0001`, one derived seed per state and
  per case. A failure prints the seed, state index, byte, plan and both states.
* **Inputs are checked too.** Register, memory-at-`H:L` and immediate draws are biased to
  `0x00 0x01 0x7F 0x80 0xFF` and to values related to `A` (`A`, `-A`, `A+-1`). The run asserts
  that all 31 conditional jump/call/return bytes (aliases included) are seen both taken and
  not taken **at every stack depth 0 to 7**,
  in cases that executed, and at the page end (3-byte jumps and calls at PC `0x3FFD`, returns at
  any page-end PC), and that every
  one of the 88 flag-writing bytes (ALU, `INR`, `DCR`) is seen with `Z = 1` and `Z = 0`
  (`SUB A`, `XRA A`, `CMP A` always give zero and are asserted to show only `Z = 1`). Each
  assertion has a negative control with exactly one gap. Four simulator mutants that earlier
  versions missed are caught (scratch copy, not committed): the zero column of `condition_met`
  forced false, `INR` not setting `Z` on the `0xFF` wrap, a Z-true conditional return that does
  not shift the stack at depth 0, and `CTZ` taken at depth 7 that does not push.
* **Tagged, not hidden.** Differences are classed `Disagreement` or `ErrorPayloadOnly` and
  counted; today both counts are 0. The 63 undefined bytes show up as `UnknownOpcode` with
  state unchanged; the halted corner shows `Halted` for every byte.
* **Test of the test.** `mutation_controls_*` plant a flipped register bit, each of the four
  flags, a stack word (PC and slot 7), the depth, a memory byte, an output and an input latch,
  `halted`, the result kind and two trace-content faults (`a_after`, mnemonic) into either side
  of a real agreeing pair; every one must be reported. `planted_fault_*` and the allow-list
  tests send a fault through the same runner and accounting as the real run. A known
  disagreement may only be allow-listed with byte, field and both values, and an entry that
  never fires fails the run.

Where the two oracles disagreed the tests would branch on `oracle.label()` and say so in the file
header. At the time of writing they agree on every pinned point.

Not covered: the Python assembler (the findings also name it); this ledger is Rust only.

## Usage

```bash
cargo test -p ingot8-oracle-ledger
```

```rust
use ingot8_oracle_ledger::{for_each_oracle, probe};

for_each_oracle(|oracle| {
    // 0x07 is RTC (the encoder's old RET); both oracles decode it so.
    assert_eq!(probe(oracle, &[0x07, 0, 0]).unwrap().mnemonic, "RTC");
});
```
