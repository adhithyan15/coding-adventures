# ingotg1-proofs

The Ingot-G1 chip client of the hardware-proof engine (`hw-proof`, VER18): GPU00 slices **G1-09**
(issue #21672) and **G1-10** (issue #21673). It supplies the netlists of the Ingot-G1 shader GPU (`ingotg1-netlist`, built at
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
| P5 | `gate/ingotg1/top/lane{i}-noninterference`, i = 0..3 | the two-copy product of the chip's next-state logic | miter (lane i fixed, the others free) | checked |
| P7 | `gate/ingotg1/top/budget` | a cut of the chip: `h` to `rom_addr`, `start`, `dload`, next `h` | miter + all 2^10 `h` | checked, exhaustive |
| P5s | `gate/ingotg1/top/display-b{b}`, b = 0..5 | a cut of the chip: the select of colour bit b | miter + all 2^6 inputs | checked, exhaustive |
| P5s | `gate/ingotg1/structural/noninterference` | the flat chip | cone-of-influence traversal (`receipts/structure.txt`) | structural |
| P7 | `gate/ingotg1/structural/budget` | the budget cut | structure, B1, B2 (`receipts/structure.txt`) | structural |
| P6d | `gate/ingotg1/top/pin-timing` | the whole chip | every pin every clock, 841,600 clocks (`receipts/structure.txt`) | tested |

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

P10 (hostile ROM) is `tests/hostile.rs`, rung `tested`, and is not a receipt row. P9 is G1-12, and
P6a/P6c are the timing brick's own rows.

**What the G1-10 rows do and do not say.**

* **P5 is a collapsed miter on the real chip.** The product holds lane i's state and all shared
  state equal across the two copies and frees the other three lanes; it compares lane i's 45 flops
  and the 43 shared flops that are not display flops. On a chip with no lane-to-lane wire the next
  state of those flops does not read the free state at all, so after structural hashing the two
  copies are the same net and the XOR is the constant 0: the row is UNSAT with no conflicts, and
  its four CNF certificates are identical (the rows differ by the netlist hash). That is the
  expected result for a sound chip, not a weak miter: the controls (a lane's `r1` into another
  lane's `rs` mux, one lane's `moff` into another's write enable, a lane's `moff` into `done`, a
  lane's `d` into `grp`) come back SAT with a counterexample that replays on two runs of the
  concrete faulty chip, and so are a `done` that reads a colour flop (SAT on all four miters) and a
  lane-0 flop that reads one (SAT on lane 0's miter only). The six colour flops are **free per copy
  and not compared** (their next value reads every lane's `d` by design, so holding them equal would
  not be inductive); the compared flops must not read them at all, and P5s (b) says the same of the
  shared side's closure. P5s (c) and the rows `top/display-b{b}` say what the colour flops read.
  The multi-step reading of P5 (the copies stay equal on the 43 shared flops and lane i's 45 flops
  forever) uses the miter **and** P5s clauses (a) (each lane reads only shared nets and its own) and
  (b) (no lane or colour flop in the closure of the shared side); the manifest's P5 rows
  (`evidence/hw-claims.json`) therefore lean on the P5s record in `receipts/structure.txt`, which is
  not in the manifest.
* **P5s is a graph traversal** (kind `structural`, not `exhaustive`): each lane reads only shared
  nets and its own flops; the closure of the shared and sync flops holds no lane or display flop;
  each colour flop is `AND(shown, active)` with `shown` reading exactly the four `d` bits and
  `h[2]`, `h[3]`. It cannot tell `h[3:2]` from `{h[2], h[3]}` (the same read set): the display
  function rows `top/display-b{b}` do, and so does P6d.
* **P7** enumerates all 1024 values of `h` on a cut of the real chip. B1 (a group of 16 slots
  restarts on `h mod 16`, 800 = 50 x 16) and B2 (16 slots, 17 bytes refused) are in the structure
  record. B2 is a `const _: () = assert!(..)` over `ingotg1_netlist::SLOTS`, `ingotg1_isa::opcodes::SLOTS`
  and 16 (this program edits no other crate, so it is not one constant shared by brick, assembler
  and validator: a divergence from GPU00 7.6), plus the runtime 16-accepted / 17-refused check.
  `rom_addr` and `dload` are read off the pins; `start` is **found by pattern** (the one NOT of the
  one OR4 over `h[3:0]`) and the cut does not check that `u_front` reads it: P5s (a) and the lane cuts
  of P3/P4 cover the consumers. An unreachable `h` goes to 0 in the specification, as in the chip.
* **P6d is a simulation** (rung `tested`): 841,600 clocks from reset, every pin every clock, the
  colour against the closed forms of the eight golden shaders (from clock 32: the colour flops
  are not defined by the spec until the pipeline fills). `hold` is low in frame 0 and high from
  frame 1, so one run checks the increment of `f`, the freeze, and the `hold` pin number: a `hold`
  read from another `uio_in` bit fails at the third frame. The trace of the pins is hashed into
  the record. The colour pins come from a pin order written out in `timing_spec.rs` from GPU00
  section 5 (a test compares it with the generator's `UO_COLOUR_BIT`). What the simulation reads and
  does not: `uio_out` and `uio_oe` are read on simulator lane 0 only; `uio_oe` is checked every clock
  but is **not** in the trace hash; the `uio_in` bits other than `hold` (and `ui_in` aside from the
  ROM byte) are always 0. The `shown AND active` gate of the colour flops has only the `tested`
  P6d row (the display rows cut it away); `f` is read off the flops at clocks 0, 420,000, 840,000
  and the end and printed as a measurement.
* **Equivalent mutants (not misses).** Lane `go` tied to constant 1 (the pipeline is gated by
  `done` and the mask, so it has no effect) and swapping `h[0]` and `h[1]` inside the lead's
  nibble decode (the NOR4 start decode is symmetric in those bits) change no checked behaviour
  except that the second is visible in `rom_addr`, which the pin simulation compares.
* The structure record is not in `evidence/hw-claims.json`: the manifest reader has no kind for
  structural or tested claims, and this program does not invent one. The rung words are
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

## Coverage

The two 841,600-clock simulations make the release test run long; measure coverage with

```text
cargo tarpaulin --manifest-path code/programs/rust/ingotg1-proofs/Cargo.toml --release --locked --timeout 1800 --out Stdout
```

Tests that write scratch files use a unique `ingotg1-<tag>-<pid>-<n>-<nanos>` directory under the
system temp directory, made with `create_dir` and removed by a drop guard.

## Usage

```text
cargo run --release -- gen            # run P1, P2, P6b, write receipts/blocks.txt
cargo run --release -- gen-top        # run P8, P3, P4, P5, P7, display (real chip), write receipts/top.txt
cargo run --release -- gen-structure  # P5s, P7 structure, P6d (about 20 s), write receipts/structure.txt
cargo run --release -- gen-evidence   # receipts -> evidence/hw-claims.json
cargo run --release -- check          # regenerate in memory, compare byte for byte
cargo run --release -- check-top
cargo run --release -- check-structure
cargo run --release -- check-evidence
```

Exit 0: current. Exit 1: a finding (a counterexample, a stale receipt, or a netlist the structural
checks refuse: `HW10`). Exit 2: bad arguments or file trouble. `check` re-solves every miter, re-checks every DRAT certificate and re-runs every control.
