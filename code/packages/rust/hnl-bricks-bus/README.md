# `hnl-bricks-bus`

The bus brick family for [`hnl-builder`](../hnl-builder) (ING05, see
`code/specs/ING05-ingot-brick-kit-v1.md`).  So far (slice B-cbus, #23301) it holds the **`cbus4`
protocol monitor**: a referee for the small bus between the Ingot-4X core and its memory and
port bricks.  The signals are owned by ING04 section 5.2; this crate only checks them.  Slice B5
(#21581) added the **address decoders** `port-decoder` and `mmio-decoder`.

| item | what it is |
|---|---|
| `cbus4_monitor*` (`Cbus4Cfg`, `Cbus4Sigs`, `Cbus4Buses`, `Cbus4Out`) | the monitor netlist, inline, module and instance forms |
| `check_cbus4_slave` | structural check of a slave netlist |
| `check_cbus4_master` | structural check of a master netlist (ING04 5.2: no output depends on `rdata` within a clock) |

## The address decoders

```rust
use hnl_bricks_bus::{addr_decoder_module, DecodeEntry, DecoderCfg, DecoderKind};
use hnl_builder::NetlistBuilder;

let cfg = DecoderCfg {
    kind: DecoderKind::Mmio,
    addr_w: 16,
    table: vec![
        DecodeEntry { base: 0x0000, size: 0x8000, select: 0 }, // ROM
        DecodeEntry { base: 0x8000, size: 0x2000, select: 1 }, // RAM
    ],
};
let mut b = NetlistBuilder::new("top");
let name = addr_decoder_module(&mut b, &cfg); // mmio_decoder_a16_n2_<12 hex>
# let _ = name;
# b.finish().expect("builds");
```

Ports: `addr[addr_w]`, `en` in; `sel[n]`, `hit` out.  `sel[i]` is the line of the record whose
`select` is `i`.  Every range is `2^k` addresses starting at a multiple of its size; a
`port-decoder` record is exactly one port.  A bad table is a `DecoderError` and no gate is made.
The claims are in `brick-proofs` (`contracts/port-decoder.md`, `contracts/mmio-decoder.md`):
`checked` and `exhaustive` for the registered tables only, at most 64 lines.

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
asynchronous reset or set pins; what reaches `D` shows only a clock later.  That holds only for edges of the
bus clock, so both checks also require every flip-flop to be clocked by the 1-bit input `clk`
itself (no other input, no gated or derived clock).  Nor may `clk` be used as data: it may not be
in the combinational cone of a slave's `rdata` or of a checked master output, because such a value
changes partway through a bus clock even with no flip-flop at all.  (With flip-flops on `clk`, HNLF
itself already refuses `clk` as data, and the check reports the netlist as not valid.)  Driving a
flop's `CLK` pin is not a use as data.

### Notes on the structural checks

* A netlist may have at most 64 input ports: a cone is held as a `u64` mask, one bit per port.
* The cone masks are 8 bytes per id, so a maximal netlist (2^23 ids) makes a check allocate up to
  64 MiB.
* On a master only the eight named outputs of ING04 section 5.2 are checked (`exec`,
  `src_strobe`, `src`, `cm_rom`, `cm_ram`, `opa`, `wdata`, `rom_addr`).  Any other output may
  depend on `rdata`.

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
