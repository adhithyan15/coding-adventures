# DT00D — Reproducible C++ synchronized-graph measurements

## Scope and fixture

Add a package-owned opt-in C++17 benchmark for the existing
`ca::graph::ConcurrentGraph`; do not change `Graph`, `ConcurrentGraph`, or
their consumer APIs. Compare `Repr::AdjacencyList` and
`Repr::AdjacencyMatrix` using one deterministic, prebuilt vector of canonical
undirected edges per case. Use padded node names `v000` onward, one fixed
documented PRNG seed, and node counts 64 and 192. For each count measure a
connected sparse path of `V-1` edges, a medium graph of `4V` edges, and a
dense graph of `floor(V(V-1)/4)` edges. Add extra medium/dense edges from a
seeded permutation of the remaining canonical pairs. Every representation
receives exactly the same node names, edge pairs, weights, and insertion order.
Build fixtures before the clock starts. Validate counts, canonical node/edge
checksums, and property/weight parity before each measured case. Derive the
expected digest from the prebuilt node/edge fixture and a separate local
weight-update model, not from either `Graph` representation or mutual parity
alone; a shared error in both representations must fail.

## Workloads and statistics

Measure three primitive patterns on each independent owner: (1) write an
existing edge with alternating weights through transactional clone-and-swap;
(2) obtain a detached `snapshot()` and consume its size and one edge weight;
(3) one-thread, deterministic mixed sequences of 90 `has_edge` reads plus ten
writes, and 50 reads plus 50 writes. The mixed sequences measure method costs
without claiming a contention or fairness result. Each sample uses 100
operations, with three unreported warmup batches and eleven reported batches
per case. Use `std::chrono::steady_clock` and compute nanoseconds per
operation; preserve all raw samples and report median, interquartile range,
minimum, and maximum. Validate the expected final weight and canonical graph
checksum after each batch. A write-containing batch must end with a changed
weight/digest, then reset to the initial state outside the timer and verify
that reset before the next batch; otherwise skipped writes could pass. Assert
the expected consumed-read contribution for every batch as well, so skipped
reads cannot pass merely because the topology is unchanged. A negative control
deliberately corrupts one
expected checksum and must be rejected. Provide a single-byte or explicit
case replay selector for investigating a failed case.

The benchmark runner compiles with explicit C++17 optimization, strict
warnings, and `-pthread`, and runs a deterministic self-check and the negative
control before accepting measurements. Record the actual CPU model, OS,
compiler version and flags, clock, fixture seed/sizes, operation counts,
sample count, and raw rows in a checked-in package artifact plus a scoped
verification receipt. Record PMU counters only if the host permits an actual
counter run; otherwise say unavailable. Do not put timing thresholds in
`BUILD` or claim one representation always wins. Existing 46-command BUILD,
boundary/corpus checks, and a normal full-tree CI plan remain separate gates.

## Evidence limit

These are machine-specific, single-process observations under specified
fixture shapes. They do not prove CPU cache misses, a general speedup,
multithreaded fairness, or starvation behavior. A measured timing difference
must not be presented as a SAT/property proof. The self-check and negative
control establish fixture/measurement wiring only; the owner correctness
evidence is in DT00B/DT00C and its verification receipt. Distinguish Linux
execution from inspected Windows ordering and hosted CI.
