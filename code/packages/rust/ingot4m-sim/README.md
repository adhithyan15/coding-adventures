# ingot4m-sim

A behavioural model of the whole **Ingot-4M** microcontroller: the Ingot-4X core
(4004-instruction-set compatible, plus `HLT`), on-die ROM, one RAM chip, input pins
you can set, output pins, and a pin-change log. Issue #22964 (ING04 slice M0).

It is written separately from any netlist, so that it can be the lock-step oracle
for the Ingot-4M top (#21614).

## How it fits

```text
   intel4004-simulator          ingot4m-sim                       M1 netlist top (#21614)
   (the 46 instructions)  --->  + 256-byte ROM, 1 RAM chip  <---  compared clock by clock
                                + pins, synchroniser, log
```

## Usage

```rust
use ingot4m_sim::{demos, Ingot4m, Pin};

let mut chip = Ingot4m::new(&demos::keypad())?;
chip.set_rdr_pins(0b0100)?;      // third key of the column
chip.run(8)?;
assert_eq!(chip.output(Pin::RamPortOut), Some(3));
for change in chip.pin_log() {
    println!("clock {}: {:?} {} -> {}", change.clock, change.pin, change.from, change.to);
}
# Ok::<(), ingot4m_sim::SimError>(())
```

`step` runs one instruction and reports its clocks; `run` runs to `HLT` or a step
limit; `reset` is the reset pin; `snapshot` gives the architectural state for a
lock-step comparison. A lock-step harness that wants the oracles' environment uses
`Config { wiring: PortWiring::LoopBack, sync: InputSync::Direct }`.

## Spec conformance (ING04)

| Rule | Where | Here |
|---|---|---|
| 46 instructions plus `HLT` (on) | 1, 4.4 | from `intel4004-simulator`; `HLT` always on |
| `FIN`/`JIN` read the next page at a page end | F1 | yes (the behavioural oracle's reading) |
| `0x02..=0x0F`, `0xFE`, `0xFF` are one-byte `NOP` | 4.4 | yes |
| `JCN` bit 0 true when `TEST` reads 0; unused pin tied high | 3.5 | yes |
| Two flops on `TEST` and each `RDR` pin | 3.5 | yes; `InputSync::Direct` for a harness |
| `SRC` ignores bits `[7:6]` | 3.3 | yes |
| One RAM chip, `DCL` ignored | 7 (R1), 11 | yes; `bank_ignored()` is what the K4 guard would reject |
| `RDR` reads pins (deployed) or loops back (oracle profile) | F4, 3.3, 11 | `PortWiring::Pins` (default) or `LoopBack` |
| `WRR` and `WMP` drive output latches | 11 | two separate 4-bit groups |
| Reset clears every core, RAM and output flop | 3.1, 6 | yes; synchroniser flops have none (ING05 `input-sync`) |
| Clocks: 2 for two-byte instructions and `FIN`, else 1; 1 idle when halted | 6, 10.2 | yes |
| Unprogrammed ROM reads `0x00` | F12 | yes |

Not modelled: `core_en` (tied high at Level 1), the debug peek (use `snapshot`),
and `shift-register`.

## Spec gaps

The spec does not settle these. Each has the choice made here, to be confirmed
before M1.

1. **`RDR`.** Section 3.3 lists Ingot-4M under the profile with loop-back `RDR`;
   section 11 says `RDR` reads the pins. Both are offered; pins are the default.
2. **Leaving the ROM.** Section 11 allows 64 to 256 bytes and does not say what
   happens past them, or what the PC width is. Images of 1 to 256 bytes are
   accepted and padded with `NOP`; any fetch, operand, jump or `FIN` read past
   `0xFF` is refused and changes nothing. The W=8 Tiny Tapeout window, which
   truncates `JUN`/`JMS` targets (section 9), is not modelled.
3. **Physical pin map.** Which `ui_in`, `uo_out` and `uio` pins carry which port is
   not given. The model names pin groups instead.
4. **`shift-register`.** Nothing says how the core drives it, so it is left out,
   and with it the key-and-display demo.
5. **`DCL` with one chip.** "Ignored" is followed literally: the chip answers
   whatever `cm_ram` would be. A netlist that wires the chip to `CM-RAM0` only
   would differ for non-zero banks.
6. **Synchronisers at power-on.** Assumed to hold the pins' steady values.
7. **Demo listings.** Not given; `src/demos.rs` has four written here.

## Limits of the evidence

Everything here is **tested**, no higher rung. The instruction semantics are those
of `intel4004-simulator`, so a fault in it is shared: a lock-step of M1 against
this model is not independent of that oracle. The 21-opcode Ingot-4 subset gets a
second vote from `ingot4-isa`.

## Build

```sh
sh -e BUILD
```
