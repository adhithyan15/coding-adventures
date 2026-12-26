# ingot4x-isa

The **Ingot-4X instruction set as one function**: the 46 instructions of the 4004 instruction
set, plus the repository's `HLT` convention, written once over `hw_proof::BvDomain`
(ING04 slice K1, issue #21601). The contract is
[`ISA-ingot4x-step-model.md`](../../../specs/ISA-ingot4x-step-model.md).

## Where it fits

```text
   ING04 (the chip)          ISA-ingot4x-step-model (the rules)
          \                               |
           \                              v
            \                      ingot4x-isa  <-- this crate
             \                   /       |        \
              v                 v        v         v
         netlist (K2..)   lock-step  fuzz   AIG for the refinement (P3)
                          (intel4004-simulator, intel4004-gatelevel)
```

`ingot4-isa` is the 21-opcode precedent. This crate does not depend on it or on any netlist.

## The step

```text
   step : (state, byte0, byte1, fin_byte, rdata, test, core_en) -> (state', io, ...)
```

* `state` is 25 fields, 123 bits at `W = 12`: `pc`, `acc`, `cy`, `R0..R15`, three stack slots,
  `sp`, `halted`, `dcl`.
* Program ROM, RAM, ports and the `SRC` latch are **outside** the core. The core sees bytes and
  a read nibble, and emits the `cbus4` request `io`.
* `test` is the **pin level**. `JCN`'s bit-0 condition is true when it is **0**, so the
  harnesses tie it to the constant `TEST_PIN_NOT_ASSERTED = 1`.
* `W` is 8 to 12. Every step carries a tag, so an undefined byte is never silent.

## Usage

One `ADD`, as numbers:

```rust
use ingot4x_isa::concrete::{step_one, Case, CoreState};
use ingot4x_isa::Isa;

let isa = Isa::new(12)?;
let mut before = CoreState::default();
before.arch.acc = 9;
before.arch.regs[3] = 8;
before.arch.carry = true;
let out = step_one(&isa, &Case::new(before, 0x83), None)?; // ADD R3
assert_eq!((out.next.arch.acc, out.next.arch.carry), (2, true));
# Ok::<(), ingot4x_isa::IsaError>(())
```

The same function as a circuit:

```rust
use ingot4x_isa::symbolic::{bit_blast, DEFAULT_MAX_ANDS};
use ingot4x_isa::Isa;

let circuit = bit_blast(&Isa::new(12)?, None, DEFAULT_MAX_ANDS, None)?;
assert!(circuit.ands() > 1000);
# Ok::<(), ingot4x_isa::IsaError>(())
```

A whole machine (core plus the lock-step environment), one instruction at a time, is
`env::system_step`; `IsaOracle` wraps it as a `cpu_lockstep::Oracle`. See the crate
documentation for the worked program.

## The lock-step environment is not a reference model

`env::Env` holds RAM, status characters, ports and the `SRC` latch so that core plus
environment can be compared with the two 4004 oracles. No brick claim may cite it. When the
ING05 B3 `ram-model` (#21579) and the port side, ING05 B4 `port-latch` / `gpio` (#21580),
land, a differential test against them is to be added (TODO in `src/env.rs`). The ING07
chip-local `port-model` (#21833) consumes the port bricks and does not own them. Slice C4
(#21603) reuses this environment.

## How it is tested

| test file | what it does |
|---|---|
| `tests/directed.rs` | all 240 defined bytes against both oracles, exhaustive over small footprints, page ends directed |
| `tests/fuzz.rs` | the state-randomised differential fuzz of ING04 10.3.1, with vacuity guards and one sensitivity control per `Defect` |
| `tests/lockstep.rs` | golden programs G1-G7, G5e, U1; every memory instruction; the three `0xFFF` cases; F17 |
| `tests/defects.rs` | each `Defect` killed at the first affected instruction on a directed program |
| `tests/model.rs` | rules the oracles cannot vote on: `TEST` asserted, `core_en = 0`, halted, `HLT` disabled, undefined bytes, `sp = 3`, `W = 8`, `dcl[2]`, the `io` table |
| `tests/symbolic.rs` | AIG equals concrete; `io` never reads `rdata`; no instruction reads an unused input (structural, on the AIG) |

A longer fuzz campaign, or one case replayed:

```sh
INGOT4X_FUZZ_CASES=20000 cargo test --release -p ingot4x-isa --test fuzz -- --nocapture
INGOT4X_FUZZ_SEED=0x140040001 INGOT4X_FUZZ_CASE=17 cargo test --release -p ingot4x-isa --test fuzz
```

A replayed case number must be below the case count, so replaying a case of a longer campaign
needs the same `INGOT4X_FUZZ_CASES`. More than 1,000,000 cases needs
`INGOT4X_FUZZ_UNBOUNDED=1`.

A replayed case must either agree on at least one step, or end on a checked refusal: an
undefined byte, or a two-byte instruction at `0xFFF` that only the model can run. A case that
reaches the step limit with no agreed step is refused.

## Status

**Tested** (VER31): agreement with the two 4004 oracles by lock-step and fuzz. It says nothing
about a netlist, and nothing here is called proved. The oracles cannot vote on `TEST`
asserted, `core_en = 0`, undefined bytes, `dcl[2]`, `src[7:6]`, the `cbus4` outputs or
`sp = 3`; those rest on the spec and the unit checks.
