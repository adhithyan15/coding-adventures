# ingotg1-proofs

The Ingot-G1 chip client of the hardware-proof engine (`hw-proof`, VER18): GPU00 slice **G1-09**
(issue #21672). It supplies the netlists of the Ingot-G1 shader GPU (`ingotg1-netlist`, built at
the O1 configuration: **four lanes of eight bits**, `tt_um_ingot_g1`), their specifications, and
the claim ids, and asks the engine for evidence. Nothing here is a proof system: the engine
(`hw-proof`: AIG import, miter, CDCL SAT, DRAT, enumeration, sabotage controls) does the work, and
this program says what is to be checked.

## What is checked

| # | claim id | netlist | rows | rung |
|---|---|---|---|---|
| P1 | `gate/ingotg1/lane-alu` | `ig1_lane_alu_w8` | miter + all 2^20 inputs | checked, exhaustive |
| P2 | `gate/ingotg1/decoder` | `ig1_decoder` | miter + all 2^9 inputs | checked, exhaustive |
| P3 | `gate/ingotg1/lane-step` | `ig1_pipe` = `ig1_front` + `ig1_lane` | miter (one clock, all states) | checked |
| P4 | `gate/ingotg1/lane-mask` | `ig1_pipe` | miter, mask rules M1 to M4 stated separately | checked |
| P6b | `gate/ingotg1/lead/decode` | `ig1_lead`, decode piece | miter + all 2^20 `(h, v)` | checked, exhaustive |
| P6b | `gate/ingotg1/lead/f-counter` | `ig1_lead`, f piece | miter + all inputs and states | checked, exhaustive |
| P6b | `gate/ingotg1/lead/strobes` | `ig1_lead`, strobe piece | miter + all inputs and states | checked, exhaustive |
| P8 | `gate/ingotg1/top/reset` | `tt_um_ingot_g1`, 229 flops | reset claim: all zero | checked |
| P8 | `gate/ingotg1/top/reset-pins` | the chip, every flop tied to 0 | miter + all 2^19 inputs | checked, exhaustive |

P10 (hostile ROM) is `tests/hostile.rs`, rung `tested`, and is not a receipt row. P5, P5s, P6d and P7
are slice G1-10, P9 is G1-12, and P6a/P6c are the timing brick's own rows. The rung words are
`tested < bounded < exhaustive < checked`: nothing here says more than `checked` or `exhaustive`.

Every row carries the engine's own sabotage control (a one-edit mutant that must come back SAT with
a model that replays). The **named** sabotages of GPU00 section 7.2 (`src/sabotage.rs`) are run by
`tests/sabotage.rs`: each must be rejected, and its counterexample must replay on the concrete
netlist.

## How it is built

```text
ingotg1-netlist --from_netlist--> FlatNetlist --cutnet--> pieces --+
                                                                   |   alu_spec decoder_spec pipe_spec
                                         hw_proof::gen / check <---+   mask_spec lead_spec reset_spec
                                                   |
                         receipts/blocks.txt  receipts/top.txt  --> evidence/hw-claims.json
```

* `src/blocks.rs` builds the netlists. The lane is checked through a **harness** (`ig1_pipe`:
  `ig1_front` and `ig1_lane` wired as `build_top` wires them), because `ig1_lane` takes the
  decoder's control lines as inputs and is undefined for combinations the decoder cannot produce.
* `src/cutnet.rs` cuts a flat netlist at chosen nets (new inputs for the cut nets, tied or dropped
  flops). `ig1_lead` is checked in three pieces cut from the module the chip ships, so the largest
  enumeration is 2^20.
* `*_spec.rs` are the specifications: written from GPU00 sections 2 to 4 and the ISA model
  (`ingotg1-isa`), not from the netlist generators. Each is hashed into its receipt rows.

### Divergence from the spec text (recorded in GPU00 sections 4.6 and 7.8)

Section 4.6 states `g` and `y` on the reachable counters (`h < 800`, `v < 525`). The netlist is
total, and an enumeration over all inputs needs a total specification, so P6b states the total
function (equal to section 4.6 on every reachable pair: `tests/specs.rs` checks all 800 x 525).

## Usage

```text
cargo run --release -- gen            # run P1-P4, P6b, write receipts/blocks.txt
cargo run --release -- gen-top        # run P8, write receipts/top.txt
cargo run --release -- gen-evidence   # receipts -> evidence/hw-claims.json
cargo run --release -- check          # regenerate in memory, compare byte for byte
cargo run --release -- check-top
cargo run --release -- check-evidence
```

Exit 0: current. Exit 1: a finding (a counterexample, a stale receipt). Exit 2: bad arguments or file
trouble. `check` re-solves every miter, re-checks every DRAT certificate and re-runs every control.
