---
category: Rust
---

# llvm-cov report scores a generic function by its single best instantiation, not the union across test binaries

Measuring branch coverage of `hardware-vm`'s generic `HnlSimulatorG<L>` with
`-C instrument-coverage -Z coverage-options=branch`, a per-location union of
every test binary's counts said 0 branches missed, while `llvm-cov report` said
3 missed (95.83%).  Each test crate monomorphizes its own copy of the generic
functions, and the report takes the one instantiation with the most coverage per
function; it does not add the instantiations up.  A branch covered only by a
different test crate than the one that covers the rest of the function counts
as missed.

What to do: find the misses with `llvm-cov export` (JSON), group instantiations
by function, take the best one, and list its uncovered branches.  Then put the
missing cases (here: a second clock port, the work-budget error, the join case
of `levelize`) in the same test crate as the rest, or in the library's own
unit tests, rather than in yet another file.
