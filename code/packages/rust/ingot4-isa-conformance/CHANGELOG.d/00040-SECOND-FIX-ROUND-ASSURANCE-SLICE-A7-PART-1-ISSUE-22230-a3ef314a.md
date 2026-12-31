### Second fix round (assurance slice A7 part 1, issue #22230)

- **`SimMachine` no longer leaks state between vectors.**  It reused one simulator and
  overwrote only the `ArchState` fields, so RAM, bank, ports persisted: `UNDEF.RDM` agreed on
  the simulator only because `UNDEF.RAM-and-io-row-E` (WRM, acc=5) had run just before it.  Each
  case now runs on a freshly constructed simulator; `UNDEF.RDM` is `oracles model net` with an
  `implement` why covering both 4004 oracles; the assertion is now `count(Sim) == count(Gate)`.
  New test `every_listed_vote_holds_on_freshly_constructed_machines` checks every sim/gate vote on
  a machine set built for that vector alone (order independence).
- **Vacuous 4004 votes removed.**  `UNDEF.SRC-p0`, `UNDEF.SRC-p7`, `UNDEF.DCL`,
  `UNDEF.RAM-and-io-row-E` and `UNDEF.WPM` agreed with the NOP only because the oracle's side
  effect lies outside `ArchState`.  They are excluded with the new cause `unobservable`, which the
  restriction test accepts only when the raw oracle agrees and the byte is outside the PF46
  opcode table.  Votes on the 183 vectors: model 183, `intel4004-simulator` 131 -> 125,
  `intel4004-gatelevel` 130 -> 125, netlist 181.
- **Test wording.**  The restriction test's doc comment now says the TEST / halted / `sp = 3` /
  4 KiB refusals come from `oracle_domain` (close to circular); the genuine arms are
  `UnknownOpcode`, `masked`, `implement` and `unobservable`.
- **Docs and dead code.**  `machine.rs` notes the netlist's IR flop residue after the driver
  (a `JUN` first byte, outside `ArchState`); the unreachable duplicate-oracle check in
  `vector.rs` `finish` is removed (`parse` rejects duplicates).

