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
| P6b | `gate/ingotg1/lead/decode` | `ig1_lead`, decode piece | miter + all 2^20 `(h, v)` | checked, exhaustive |
| P6b | `gate/ingotg1/lead/f-counter` | `ig1_lead`, f piece | miter + all inputs and states | checked, exhaustive |
| P6b | `gate/ingotg1/lead/strobes` | `ig1_lead`, strobe piece | miter + all inputs and states | checked, exhaustive |
| P8 | `gate/ingotg1/top/reset` | `tt_um_ingot_g1`, 229 flops | reset claim: all zero | checked |
| P8 | `gate/ingotg1/top/reset-pins` | the chip, every flop tied to 0 | miter + all 2^19 inputs | checked, exhaustive |
| P3 | `gate/ingotg1/top/lane{k}-step`, k = 0..3 | `tt_um_ingot_g1_lane{k}`: **a cut of the real chip** (front end + lane k) | miter (one clock, all states) | checked |
| P4 | `gate/ingotg1/top/lane{k}-mask`, k = 0..3 | the same four cuts | miter, mask rules M1 to M4 stated separately | checked |

Which object each row is about, in one line: P1, P2 are the modules `ig1_lane_alu_w8`, `ig1_decoder`;
P6b are three cuts of the module `ig1_lead` (decode, f counter, strobes); P8 is the whole chip, and
the chip with every flop tied to 0; **P3 and P4 are cuts of the whole chip** `build_top(4, 8)`, one
per lane. The lane cuts keep the 9 flops of the front end and the 45 flops of `u_lane{k}` and free
the 28 flops of the timing brick and the frame counter (`h`, `v`, `f` take every value). The
specification reads `t = h[3:0]`, `x` and `y` from the P6b decode function, `f`, `lane_id = k` and
`rst = NOT rst_n`, so a fault in `build_top`'s own instance wiring is seen: `tests/wiring.rs`
plants the `mset`/`mnot` lines crossed, lane `k` given another lane's `x`, and `lane_id = k + 1`,
and requires every one to be rejected on its lane with a replaying counterexample. (An earlier
version checked a hand-wired harness `ig1_pipe` and accepted all three. The harness is no longer a
receipt row; it stays in `src/sabotage.rs` as the carrier of the named faults of the lane's own
hooks, which `build_top` cannot be asked to plant.)

**What the lane rows do and do not say.** A lane row of `receipts/top.txt` records the hash of the
**cut** `tt_um_ingot_g1_lane{k}`, not of the chip; the chip's hash is only in the `top/reset` row.
That the cut came from that chip is not written in the receipt. It holds because `gen-top` and
`check-top` build `top` once, hash it for the reset row and cut the four lanes from the same value,
so a changed chip changes both and a stale receipt fails `check-top`; `tests/top.rs` also pins
the `top/reset` row and the eight lane rows to a chip and cuts built at test time.

The three **strobe** rows (`lead/strobes`) are near-definitional: the cut has 0 cells and 4 flops,
and `tick_raw` and `dload` are the `D` pins of `frm` and `grp`. "Exhaustive over 256 cases" is the
whole input space of a netlist with no logic. The content is the flop kinds and the reset, the
two-flop hold chain, the structural checks of `LeadCuts::of` (`dload` is the `D` pin of `grp`;
`tick_raw`, the `D` pin of `frm`, is in the decode logic alone, so `frm` ignores `hold`) and the
decode claim on those same two nets. See `src/lead_spec.rs`.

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

* `src/blocks.rs` builds the netlists. The lane is checked on **cuts of the real chip**
  (`lane_cut`, one per lane), because `ig1_lane` takes the decoder's control lines as inputs and
  is undefined for combinations the decoder cannot produce, so a claim over the module alone
  would be false, and a hand-wired copy of the wiring would not see a fault in the chip's.
  `src/top_spec.rs` wraps the lane specifications for the ports of a cut.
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
cargo run --release -- gen            # run P1, P2, P6b, write receipts/blocks.txt
cargo run --release -- gen-top        # run P8, P3, P4 (real chip), write receipts/top.txt
cargo run --release -- gen-evidence   # receipts -> evidence/hw-claims.json
cargo run --release -- check          # regenerate in memory, compare byte for byte
cargo run --release -- check-top
cargo run --release -- check-evidence
```

Exit 0: current. Exit 1: a finding (a counterexample, a stale receipt, or a netlist the structural
checks refuse: `HW10`). Exit 2: bad arguments or file trouble. `check` re-solves every miter, re-checks every DRAT certificate and re-runs every control.
