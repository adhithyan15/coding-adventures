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
