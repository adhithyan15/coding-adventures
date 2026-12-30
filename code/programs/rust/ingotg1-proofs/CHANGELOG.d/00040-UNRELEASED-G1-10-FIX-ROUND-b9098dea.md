## Unreleased (G1-10 fix round)

- **P5 is inductive now.** The six colour flops are `Split` (free per copy, still not compared)
  instead of held equal; the colour next-state reads every lane, so equality of the colour flops
  was not an inductive hypothesis. The real chip stays UNSAT on all four miters (still collapsed).
  New sabotage controls `NiFault::ColourIntoDone` (SAT on all four miters, also P5s (b)) and
  `NiFault::ColourIntoLane0` (SAT on lane 0's miter only). Module doc, README and GPU00 (P5 row,
  7.3 item 3) updated, including which P5s clauses the multi-step argument relies on.
- **P6d's spec side no longer imports the pin map.** `timing_spec::SPEC_UO_COLOUR_BIT` is written
  out from GPU00 section 5 and used by P6d and by `Roles::of`; a test asserts it equals
  `ingotg1_netlist::UO_COLOUR_BIT`.
- Tarpaulin: the wrong-`hold`-pin test runs one pin (5) instead of three; the README gives the
  coverage command. Scratch directories are unique, made with `create_dir` and removed by a drop guard.
- B2 is a compile-time assertion (`SLOTS` of the netlist and of the ISA, and 16); the runtime check
  stays. Divergence from GPU00 7.6 recorded in the spec. `start` is documented as found by pattern.
  `budget_cut` returns an error, not a panic, for a narrow `uio_out`.
- `structure.txt`: the P5 line is read from `receipts/top.txt` (method and clause counts), the `f`
  line is read off the frame-counter flops at clocks 0, 420,000, 840,000 and the end.
- Documented: lane-0-only reads of `uio_out`/`uio_oe`, `uio_oe` not in the trace hash, the other
  `uio_in` bits always 0, the colour gate's only row being the `tested` P6d, the manifest's P5 rows
  leaning on P5s.

