# Contract: `cbus4` (v1)

contract: pending

The protocol monitor of the Ingot-4X memory and port bus, in its **module (instance) form**, the
module `cbus4_mon_b<banks>_d<data_w>` of `hnl-bricks-bus`.  Registered sets: the real
`banks=4;data_w=4` (the bus of ING04 section 5.2) and the twin `banks=2;data_w=1`.

## Assumes

`clk` is the one clock of the bus and `rst` the monitor's reset.  The signals have the meaning of
ING04 section 5.2 (owned by ING04, not restated).  The semantics is two-valued with ideal
flip-flops (`gate.sequential.ideal-dff`).  For the `reset` row,
`gate.reset.single-clock` (a proposed assumption id).

## Guarantees

In the clock it sees them, `bad` names the rules broken (bit 0 first), with `rst = 0`; with
`rst = 1` it is 0.  Rules are numbered by their bit, from 0.  With `read = exec & !src_strobe & ((cm_ram != 0 & opa in {8,9,B,C,D,E,F}) |
(cm_rom & opa = A))`:

| bit | broken when |
|---:|---|
| 0 | `rdata != 0` while not `read` |
| 1 | `src_strobe & cm_rom` |
| 2 | `src_strobe & cm_ram = 0` |
| 3 | `(src_strobe \| cm_rom \| cm_ram != 0) & !exec` |
| 4 | `cm_rom & cm_ram != 0` |
| 5 | not `src_strobe`, and `cm_rom` with `opa` not 2 or A, or `cm_ram != 0` with `opa` 2, 3 or A |

`seen` is the OR of every `bad` since the last reset, one clock late.

## Defined but unused

- `src` and `wdata` are observed; no rule reads them (ING04 section 5.2: data that nothing qualifies is
  don't-care).
- `cm_ram` multi-hot is legal (the `published` profile).

## Timing

`bad` is combinational.  `seen` is registered: a foul appears on `seen` in the next clock.

## Reset state

`seen = 0`.  Reset is asynchronous (the kit's `DFF_R`); while `rst` is 1 both outputs are 0.

## Use

Connect the monitor beside the bus.  The proof property over a slave's netlist (`seen = 0` from
reset, with the master's signals constrained to what the core does) is **deferred to B11**, where
the first real slaves are built; no row here says anything about a slave.
**The monitor cannot see a slave's
state:** a slave that writes wrongly and drives nothing, or one that answers for a bank that was
not addressed, is found only by comparing values with a reference.  The shape rules (a slave
answers combinationally, drives no master signal and no same-clock path leads from `wdata` to its
`rdata`; no same-clock path leads from `rdata` to a master output, where a same-clock path goes
through gates and through a flip-flop's asynchronous reset or set pins) are the
structural checks `check_cbus4_slave` and `check_cbus4_master`, not netlist rows.

## Provenance

builder: `hnl-bricks-bus::cbus4_monitor_module`, written for B-cbus: gates on `opa` bits
model: `brick-models/src/models/cbus4.rs`, written for B-cbus as field comparisons (`BvDomain`)
and as `matches!` over integers (native)

The historical oracle is `intel4004-simulator`, replayed through the monitor in
`hnl-bricks-bus`.  Builder and model were written in the same author session.

## Evidence

Rows `reset`, `miter` (`checked`) and, for the twin, `exhaustive`.  The replay of the simulator's
traffic and the planted slaves are `tested` (`hnl-bricks-bus`), not receipt rows.  The real
instance has an external Verilog vote (`hnl-verilog-votes`, design `cbus4_mon_b4_d4`: Yosys
equivalence, Icarus, Verilator lint, sky130 post-map), which gives no rung; `conform` row 8 stays
`pending` (K5).

## Named sabotage

Model sabotage, each rejected in every registered set by a counterexample:

- `opa-decoded-during-src`: a read is allowed during `SRC`.
- `exec-ignored`: a read is allowed with `exec = 0`.
- `rom-read-dropped`: `RDR` is not a read.
- `rom-during-src-allowed`: rule bit 1 (`src_strobe` with `cm_rom`) is dropped.
- `reset-missing`: the flags ignore `rst`.
- `not-sticky`: the flags keep only the last clock.

Planted slaves (`hnl-bricks-bus/tests/test_replay.rs`), each rejected by the replay: registered
`rdata` (card), a slave that drives `cm_rom` and answers on it (card), `opa` decoded during `SRC`,
driving when not addressed.  One more, a RAM bank whose read
returns `wdata` (through gates, or through a flip-flop's asynchronous reset or set), breaks no
monitor rule: `check_cbus4_slave` rejects it because `wdata` is in the cone of `rdata`, and the
replay sees its wrong values.  The full single-cell sweep belongs to slice K4 and is
`pending (K4)`.
