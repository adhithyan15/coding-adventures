# Changelog

## Unreleased

### Changed (I8-01b review round 3)

- **More corners, crossed properly.** 102 forced corners (was 64): depth 0, 6, 7 and
  overflowed-by-nine-calls each crossed with all ten reachable flag states (40); depths 1 to 5
  with four flag states each, a complementary pair plus two mixed (20); each page-end PC
  `0x3FFC..=0x3FFF` crossed with all ten flag states instead of a PC/carry-coupled cycle (40);
  `H` high; halted. Random states default to 8 (110 states, 28 160 cases, about 45 s on four
  threads, about 3 minutes of CPU).
- Coverage assertions now require every conditional byte taken and not taken at **every stack
  depth 0 to 7** (counters `Stats::taken_in` / `not_taken_in`), at **PC 0x3FFD** for the 3-byte
  jumps and calls, and at some page-end PC for the returns (`taken_pe` / `not_taken_pe`), with
  negative controls for each.
- Input latches are drawn with the `edge()` bias, so `0x00` and `0xFF` appear often (`IN`).
- Finding about the harness, not the oracles: an empty stack never has leftover words (a
  return zeroes the oldest slot, F12), so the earlier "depth 0 with leftover words" shape does
  not exist; the corner is kept as a different *history* (calls then returns), and the docs no
  longer claim otherwise.
- Five simulator mutants that survived round 2 are caught (scratch copy): CTC taken at
  `0x3FFD` pushing an unwrapped address, JFC not taken at `0x3FFD` leaving PC at `0x4000`,
  RTZ taken at depth 1 not popping, RST at depth 4 not pushing, a conditional call taken at
  depth 2 not pushing; N15, N16 and the older two are still caught.

### Changed (I8-01b review round 2)

- **Corners crossed with flags.** The 18 corners become 64: five stack shapes (depth 0 clean,
  depth 0 with leftovers, 6, 7, overflowed) x the ten reachable flag states at a non-truncating
  PC, 12 page-end states, `H` high, halted. Two mutants that survived round 1 (a Z-true
  conditional return not shifting the stack at depth 0, `CTZ` taken at depth 7 not pushing) are
  caught (10 and 28 differing fields); the round-1 mutants are still caught (600 and 124).
  Random states default to 28 (92 states, 23 552 cases, about 25-60 s on four threads).
- Corner seeds no longer depend on `FUZZ_STATES` (`corner_seed_index`); `FUZZ_STATES=0` passes
  on the corners alone; replaying with a wrong count reports "wrong FUZZ_STATES".
- Per-(byte, depth) taken/not-taken counters; the coverage assertions require both at depth 0
  and depth 7 and use a static list of the 88 Z-writing bytes (INR/DCR no longer depend on
  observing a Z change); the three always-zero bytes must show only `Z = 1`.
- Targeted negative controls for every coverage assertion, a unit test of the counters in
  `Stats::record`, and a test that the allow-list guard fires with its own error.
- Allow-list entries must match byte, field and both values and must fire at least once.
- Doc and README fixes (`related`, header, seed in error messages, operand bias).

### Changed (I8-01b review round 1)

- Fuzz inputs: the flag state is drawn uniformly over the five reachable `(Z,S,P)` triples
  (before, `Z` was set only when a random byte was 0, so no state had `Z = 1`); registers,
  `M` and operands are biased to boundary values and to values related to `A`. Two oracle
  mutants (`condition_met` Z column always false; `INR` not setting `Z` on `0xFF` to `0x00`)
  passed the first version and are now caught (324 and 68 differing fields over 8 bytes each),
  checked in a scratch copy of the simulator crate.
- The run asserts input coverage: all 31 conditional bytes taken and not taken, every flag
  writer seen with `Z = 1` and `Z = 0` (`Stats` gains `z_set`, `z_clear`, `z_changed`, `taken`,
  `not_taken`, `allowed`; `fuzz::condition_taken` restates the branch rules).
- Mutation controls: trace-content faults (`TraceAAfter`, `TraceMnemonic`), and
  `planted_fault_*` tests that send a fault through the real runner and accounting (runner now
  takes a fault injector and an allow-list). The allow-list matches `(byte, field)` exactly and
  is counted separately.
- `FUZZ_STATES` must be a number and at most 100 000; failure messages print the state count and
  the instruction bytes; doc fixes (five triples, reproduce recipe, "test" not "prove").

### Added (I8-01b)

- **Oracle differential fuzz** (slice I8-01b, #21798): `tests/differential_fuzz.rs` and the new
  public module `fuzz` (`SplitMix64`, `Plan`, `Corner`, `prepare`, `run_case`, `compare`,
  `Mutation`, `Stats`). `intel8008-simulator` against `intel8008-gatelevel` over **all 256
  first bytes** from 61 randomised states (43 random + 18 forced corners: stack depth 0, 6, 7
  at random PC and at `0x3FFC..=0x3FFF`; `H` bits 7:6 set; halted; nine-call overflow), 15 616
  cases, every field of the result and of the full `Intel8008State` compared. Evidence rung:
  exhaustive over the first byte, sampled over the state. Result: **no disagreement**; the 193
  defined and 63 undefined bytes of F8 re-found by running them; errors leave state unchanged.
- Mutation controls (the test of the test) for register, flag, stack word, depth, memory byte,
  output and input latch, `halted` and result kind; error-payload-only differences are tagged
  and counted (none occur).
- Unit tests for the harness (SplitMix64 reference outputs, plan well-formedness, counters, a
  scaffold that misses its plan is reported).
- `flag_value_of_class` asserts `class <= 4`. No byte has a higher class, so its rejection
  loop would never end; the guard turns that hang into a named panic (security-review INFO).

### Changed

- I8-06a (#21760, #21761): the F4 and F7 tests that pinned the encoder/assembler disagreements
  now assert the fixed agreement (`fixed_f04_*`, `fixed_f07_*`): `RET` is `0x3F` in the encoder,
  assembler and both oracles; `OUT 17`/`OUT 21` round-trip assembler to oracle decode to latch;
  every other `OUT` port is refused by the assembler. Tests that record oracle behaviour (what
  the oracles do with `0x07`, `0x03` and the 24 `p << 1` bytes) are unchanged, except that the
  corpus-port test writes its three bytes literally since the assembler no longer emits them.

### Added

- New test-only crate, Ingot-8 slice **I8-01** (`code/specs/ING07-ingot-8.md`, section 9.1): the
  **oracle ledger**. `OBSERVED:` tests pin findings **F4 and F7 to F13** of section 3.4 on both
  8008 oracles side by side (`intel8008-simulator` and `intel8008-gatelevel`), so that a change
  to either oracle's behaviour for these findings fails a test (broader drift is I8-01b, the
  differential fuzz, #21798). Neither oracle crate is edited.
- Library: the `Oracle` trait (forwards to the two CPUs' identical public API), `for_each_oracle`,
  `boot`, `step_n`, `probe`.
- 32 tests, one file per finding: F4 `OUT p` assembles to `p << 1` (24 ports decoded one by one;
  only 17 and 21 write a latch; 25 and 29 decode and write nothing); F7 `RET` is `0x07` (RTC),
  `0x03` (RFC) or `0x3F`, `HLT` is `0x76` or `0xFF`; F8 193 defined and 63 undefined bytes
  (literal list), 37 `MOV` slots (literal list), length histogram; F9 the 16 return bytes against
  an independently restated `DDD & 3` rule over 10 flag states; F10 `IN` has 8 opcodes, `OUT` 4,
  latch bounds; F11 `reset()` versus `run()`; F12 nine nested calls and eight returns (the eighth at depth 0), seven calls then seven returns, and `RST`, against a
  restated rotating-register model; F13 `TruncatedInstruction` at `0x3FFE`/`0x3FFF`, 14-bit PC.
- BUILD, BUILD_windows, `required_capabilities.json` (no capabilities) and a committed effect
  certificate.
