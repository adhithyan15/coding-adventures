# `hnl-bricks-bus`

The bus brick family for [`hnl-builder`](../hnl-builder) (ING05, see
`code/specs/ING05-ingot-brick-kit-v1.md`).  So far (slice B-cbus, #23301) it holds the **`cbus4`
protocol monitor**: a referee for the small bus between the Ingot-4X core and its memory and
port bricks.  The signals are owned by ING04 section 5.2; this crate only checks them.

| item | what it is |
|---|---|
| `cbus4_monitor*` (`Cbus4Cfg`, `Cbus4Sigs`, `Cbus4Buses`, `Cbus4Out`) | the monitor netlist, inline, module and instance forms |
| `check_cbus4_slave` | structural check of a slave netlist |
| `check_cbus4_master` | structural check of a master netlist (ING04 5.2: no output depends on `rdata` within a clock) |

## The bus in one picture

```text
   master ── src_strobe src cm_rom cm_ram opa wdata exec ──► slaves
     ▲                                                        │
     └────────────────── rdata (OR of the slaves) ◄───────────┘
                               │
                        monitor watches it all ──► bad[6], seen[6]
```

A slave answers in the **same clock** and drives 0 unless it is being read.  A read is
`exec AND NOT src_strobe AND ((cm_ram != 0 AND opa in {8,9,B..F}) OR (cm_rom AND opa = A))`.

Rules are numbered by their bit in `bad`, from 0.

| `bad` bit | rule |
|---:|---|
| 0 | `rdata != 0` outside a read |
| 1 | `cm_rom` during `SRC` |
| 2 | no `cm_ram` during `SRC` |
| 3 | a strobe or command line without `exec` |
| 4 | `cm_rom` and `cm_ram` together |
| 5 | `opa` not of the class its command line allows |

`seen` is the same flags, sticky until `rst`, one clock late.  `cm_ram` may be multi-hot.

## Usage

```rust
use hnl_builder::NetlistBuilder;
use hnl_bricks_bus::{cbus4_monitor_module, Cbus4Cfg};

let mut b = NetlistBuilder::new("top");
let name = cbus4_monitor_module(&mut b, &Cbus4Cfg::REAL); // "cbus4_mon_b4_d4"
# let _ = name;
# b.finish().expect("builds");
```

## What it does not do

A monitor sees the wires, never a slave's state.  A slave that writes the wrong cell, or answers
for a bank that was not addressed, breaks no rule on the wires; only comparing its answers with a
reference finds it (the replay test shows both halves).  The structural checks look at the shape
of a netlist, not at its values.  "Within a clock" means through gates and through a flip-flop's
asynchronous reset or set pins; what reaches `D` shows only a clock later.

## Where it fits

```text
gate-netlist-format <- hnl-builder <- hnl-bricks-bus <- chip crates
```

The claim, contract and receipt are in `brick-proofs` (`contracts/cbus4.md`,
`receipts/cbus4.txt`), the independent model in `brick-models`.  This crate depends on neither.
The planned `rom-port-chip` and `ram-reg-chip` (slice B11) will satisfy this monitor.

## Status of the evidence

| What | Rung |
|---|---|
| netlist equals the model from every state (real and twin), reset | `checked` (SAT and DRAT) |
| the twin over every state and input | `exhaustive` |
| the simulator replay, the planted slaves, the structural checks | `tested` |
| Verilog votes (Yosys, Icarus, Verilator, sky130) on the real instance | `voted: yes`, no effect on a rung |
| single-cell sweep of the full mutant catalogue | pending (K4) |

## Tests

`cargo test -p hnl-bricks-bus`: each rule by a directed clock, sticky flags and reset, range and
define-once checks; the traffic of four 4004 programs (RAM fill and read in all banks, status and
arithmetic, ports, `SRC` before `DCL`) replayed against the simulator and against netlist slaves;
planted slaves (registered `rdata`, a slave that drives a strobe it answers on, `opa` decoded
during `SRC`, driving when not addressed), each rejected by the monitor; a RAM bank whose read
returns `wdata`, through gates or through a flip-flop's reset or set, is rejected by the
structural check and the replay, not by the monitor.
