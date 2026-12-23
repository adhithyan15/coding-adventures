# Changelog

All notable changes to the `hnl-aig` package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased] - issues #22493 and #22497

### Added

- `SymbolMeter`, `SymbolCost` and `StateSymbols::new_metered`: building a
  symbol view reports its work to an injected meter. The units are name bytes
  read, fingerprint-key comparisons and full `(name, bit)` comparisons. The
  API is additive: `StateSymbols::new` is unchanged for callers and passes
  `()`, whose empty methods compile to nothing. Valgrind counts the same
  instructions for the view with the meter calls in place and with them
  deleted. The library still reads no clock.

### Changed

- `legal_name` looks up every byte and ANDs the answers, with no early exit.
  A legal name is read to its end either way. The early-exit loop's machine
  code depended on where it was inlined: when the restructured view reloaded
  the table address on every byte, it cost 6 instructions a byte instead of
  5. The branch-free loop unrolls, so building the view now takes about a
  third fewer instructions: 427 million down to 291 million for 200,000
  names of 256 bytes. The same names are accepted and refused. Callers check
  the length first, so the scan stays bounded by `max_name_len`.

### CI

- `the_ceiling_symbol_view_stays_inside_the_time_bar` is now
  `the_ceiling_symbol_view_stays_inside_its_work_budget`. It failed 11 of 18
  scheduled main runs (issue #22493) at 4.2 to 9.4 times its floor, with the
  code unchanged. The view was timed once, after the floor had been timed
  three times, under whatever load the shared runner had by then. The test
  now asserts counts that are the same on every machine:
  - name bytes read are exactly twice the name bytes;
  - key comparisons are at least `2 (N - 1)` and at most
    `(N - 1) + 1.25 N ceil(log2 N)`;
  - there are no full-name comparisons.

  Measured at the ceiling: 2,684,354,560 bytes, 124,857,438 comparisons
  (bound 155,975,679), and 0 full-name comparisons. The counts were the
  same in three runs, one of them under 12 busy loops on 4 cores (24.1 s of
  wall clock). The 256 MB heap bound is unchanged. Seconds are printed as
  information only. The floor and `time_bar` are gone.
- New non-ignored tests, run by every build:
  `the_symbol_view_stays_inside_its_work_budget` runs the same budget at
  4,096 symbols and checks the counts are deterministic.
  `a_quadratic_or_whole_name_view_breaks_the_budget` is the negative
  control. An insertion-sort view breaks the key budget 64 times over, and
  a whole-name sort breaks the full-name bound. Both report through the
  same meter. Mutating the library the same way fails both budget tests: an
  insertion sort, a sort on the names, and a fingerprint that reads only the
  first word all fail. The last of these fails with 10,485,758 full-name
  comparisons at the ceiling.
- The 1.6 GB ceiling fixture is unchanged. The heap bound and the
  name-byte count are claims about the ceiling itself; the budget's shape is
  also checked at 4,096 symbols.

## [Unreleased] - issue #22493, earlier fix (superseded above)

The timing bar described here was later removed: the work budget in the
section above replaces it.

### CI

- The ceiling symbol-view time bar compares like with like (#22493). The floor
  was the least of three samples, but the view was a single sample taken
  afterwards, so one burst of runner load on that sample failed the bar: on a
  shared Linux runner the view took 2.09 s on a 0.34 s floor and then 4.04 s on
  a 0.55 s floor (6-7 x), against 2.2-2.7 x on a quiet machine. The test now
  runs five rounds, each timing the floor and then the view back to back, and
  compares the least view with the least floor. The bar itself,
  `max(2 s, 4 x floor)`, is unchanged, and every round's answer and heap are
  still checked. A slow algorithm is slow in every round, so it still fails.

## [0.1.0] - issue #20799 (review fixes included)

### CI

- The ceiling symbol-view test no longer asserts a bare 2 s. It took 5.9 s on
  the shared macOS runner (about 1 s locally), which ran the ceiling chain
  faster than local, so the cause is the machine (memory pressure on the 1.3 GB
  of names), not the algorithm. The test now times a floor on the same input
  (an untimed warm-up pass, then one read of every name word and one sort of
  the 16-byte keys, least of three samples) and asserts `secs < max(2 s, 4 x floor)`. Locally the floor
  is about 0.48 s, so the bar stays 2 s; a quadratic path still fails it by orders
  of magnitude, a sort on whole names or a fingerprint that collides on honest
  names (13-20 s) by an order of magnitude. The 256 MB heap bound is unchanged
  (the counting allocator makes it exact).

### Toolchain

- The symbol fingerprint reads its 8-byte words with `as_chunks::<8>` instead
  of `chunks_exact(8)`: Rust 1.100's clippy (CI's toolchain) rejects
  `chunks_exact` with a constant size under `-D warnings`. Same bytes, same
  fingerprints; `as_chunks` is stable since 1.88, so older toolchains build it too.

### Review notes, round 4
- README: the fingerprint is unkeyed, so collisions can be crafted. Lookups and duplicate detection stay exact under them (verified by review), but a table on one fingerprint costs a full-byte sort: about 0.27 s at the default limits and about 20 s at the opt-in ceiling. The README no longer claims 2 s for every ceiling case. The view's entry is described correctly (one pair per symbol, cells included).

### Review fixes, round 3
- `StateSymbols` sorts `(u64 fingerprint, u32 symbol index)` pairs and compares names only inside equal-fingerprint runs; `get` searches the fingerprint then compares bytes. Adversarial ceiling case (5,242,880 symbols, 248-byte shared prefix): about 13 s down to about 1 s, 84 MB. Ignored test and worst-case rows added.
- `check_shape` applies the name grammar to port names (`BadPortName`) and to `top` (`BadTopName`, and `TooLarge "top name length"`).
- `CutAig::state_edges(&StateSymbols, name, bit)` returns `(s[k], d[k])`; `NetlistMismatch` if the flop counts differ.
- Boundary tests for a symbol on exactly the first cell id (`SymbolNotState`) and on the id below it (`Ok(F-1)`); `symbols.rs` doc now says "bounded recursion depth (the std sort)".

### Review fixes
- `ImportLimits::max_name_len` (default and ceiling 256): every port name is length-checked before it is copied or sorted. Port names are copied once, into their `Port`; lookup binary-searches a sorted `Vec<u32>` (the cloned name map is gone). Heap above the input no longer depends on name bytes.
- Symbols are no longer read or copied by `import`. `CutAig::state_index` is replaced by `StateSymbols` (a borrowed, checked view) and `state_index(&net, name, bit)`: they refuse symbols out of id order or twice on an id, duplicate `(name, bit)` (flops and cells alike), a bit at or above the port width limit, illegal or over-long names, ids outside `[Q0, T)`, and a symbol that names a cell (`SymbolNotState`). New variants: `SymbolOrder`, `SymbolNameTooLong`, `BadSymbolName`, `SymbolBitOutOfRange`, `SymbolNotFound`, `SymbolNotState`.
- `Port::clock_bit` and `CutAig::clock_port()` mark the clock bit of an input port, which reads constant FALSE (a miter must exclude it).
- `Debug` for `CutAig` is hand-written and deterministic (no hash-table dump).
- Tests: symbol rules, name lengths, port lookup, wide clock-bearing port, `Debug` determinism, heap independent of name bytes, symbol-mutant fuzz; the fuzz documentation now says what it checks. `flop_cut` documents that its order assertions are the only guard of VER18 3.4.


### Added
- `import(&FlatNetlist)` and `import_with(&FlatNetlist, &ImportLimits)`: one HNLF netlist to a `bit_blaster::Aig`, every flip-flop cut into a state input and a next-state output (VER18 section 3).
- `CutAig`: the graph; the canonical input vectors `i` (input ids ascending, clock skipped) and `s` (flop `Q`, flop order); output edges `o(s,i)` in file order; next-state edges `d(s,i)` in flop order; per flop `FlopCut { kind, q, q_eff, r, s, d_pin, next }`; ports as `bit_blaster::BitVec` by name; state symbols; `step64` (64-lane evaluation).
- The cell table of spec 3.3 (`MUX2` as `mux(S, B, A)`, left-to-right folds) and the `q_eff` and `DFF`/`DFF_R`/`DFF_S`/`DFF_RS` next-state rules of spec 3.5, one function for both.
- `ImportError`, one variant per refusal (finding `HW01`): `ForwardRead`, `CellArity`, `FlopPinsDisagreeWithKind`, `FlopPinOutOfRange`, `OutputIdOutOfRange`, `ClockNotAnInput`, `SecondClock`, `ClockUsedAsData`, `ControlNotStateIndependent`, `PortWidthZero`, `DuplicatePortName`, `SymbolIdOutOfRange`, `DuplicateSymbol`, `TooLarge`, `LimitAboveCeiling`. Every check of spec 3.1 marked "itself" is repeated on the value; the reader and `validate` are not trusted. Messages are one line of ASCII; names are escaped and cut to 32 bytes.
- `ImportLimits` (default: the `hnl-flat` reader policy; `CEILING`: the format) with an AND-node budget.
- Tests: cell conformance (all 19 kinds, E1 and E2), the flop cut (all 4 kinds, all combinations), the mod-3 golden, the 64-lane differential test (random designs against `Machine` and `HnlSimulator64`; every Ingot-4 block; the Ingot-4 top at W = 8 and 12), determinism with pinned digests, 28 hostile tests, resource tests with a counting allocator, a structured fuzzer. Coverage 100% lines, 100% branches.
- `examples/worst_case.rs` and the worst-case table in the README.
- `BUILD`, `BUILD_windows`, `required_capabilities.json`, `effect_certificate.json`.

### Spec
- VER18 section 3.1: a clarification that unknown cell kinds are unrepresentable in HNLF and fail the build, and that resource limits are refusals. No change of meaning.
