# ingot8-isa-table-check

The **`isa-table` of Ingot-8**, as data, and the test crate that checks it. This is slice
**I8-03** of [`ING07-ingot-8.md`](../../../specs/ING07-ingot-8.md), written together with the
contract [`ISA-ingot8-step-model.md`](../../../specs/ISA-ingot8-step-model.md).

```text
 code/specs/data/ingot8/isa-table.tsv      256 rows, one per first byte (the data)
        |
        +--> this crate, library:   parse / IsaTable / Row / digest        (typed, hostile-text safe)
        |
        +--> this crate, tests:     table  vs  intel8008-simulator          every field, 256 bytes
                                    table  vs  intel8008-gatelevel          every field, 256 bytes
                                    table  vs  intel-8008-assembler         per mnemonic, both ways
                                    table  vs  intel8008-encoder            per constant
                                    simulator vs gatelevel                   256 x 6 base probes, equal
        |
        +--> later:  I8-04a `ingot8-isa` (its own `match`), I8-14 `decode-pla` (generated from the table)
```

## What a row holds

`byte, defined, length, mnemonic, class, dst, src, cond, sense, port, mem, cycles, bus`; the
format and every column are documented in the header of the `.tsv` file and in section 7 of the
contract. **193 bytes are defined and 63 are not** (the oracles refuse them; the model faults).

## How the check works

The oracles have no register setters, so each probe *executes a prologue* (`MVI`/`ORA`/`RLC`/`CAL`)
to reach a chosen state, runs the byte under test, and snapshots before and after. Each field is
derived from behaviour, not from reading the oracle: the registers an instruction changes, the
registers whose perturbation changes the outcome (the reads), whether a conditional transfer is
taken over six flag combinations, which output latch moves, whether the byte at `{H[5:0],L}`
changes or changes the outcome. Bus cycles are not observable (no oracle counts them), so they are
*built from observations* (bytes consumed, an observed read of `M`, an observed write, the oracle's own `IN`/`OUT` mnemonic), by the ING07 section 4.4 rule. The gate-level model gets the same columns with fewer perturbations than the simulator.

"Matches" means **exhaustive over the 256 first bytes for the probe states used**. It is a check,
not a proof.

## Disagreements, pinned

Where the oracles, the assembler and the encoder disagree, the table records the oracle's
behaviour and `tests/encoders.rs` pins the disagreement with its ING07 finding id: `OUT` (F4,
#21760: 22 of 24 assembler ports encode as another instruction, and ports 25 and 29 cannot be
assembled), `RET` (F7, #21761: the assembler's `RET` is `RFC`, the encoder's `RET = 0x07` is
`RTC`), `MOV` (F8: 27 of the 64 pairs the assembler accepts are not a `MOV`), and the aliases of
F9. The two oracles themselves did **not** disagree on any probe.

## Running

```bash
cargo test -p ingot8-isa-table-check      # about 30 s; the gate-level rows run as four parallel tests
```

The crate is test-only: nothing depends on it, and it needs no capability.
