# C++ synchronized graph representation measurement

## Source and method

This opt-in benchmark is stacked on the independently verified C++ graph
owner warehouse branch
`warehouse/cpp-concurrent-graph-latest-main@14653c47e9ada8267a2edc7cdd892269dd9cd146`
and spec-first commit `b4289639cb076f017501386e39962bbe7c1d508d`.
The separate spec correction commit is
`1d524b9702408f3960be927e66d2cb2d77c784cb`.
At selection, `origin/main` was
`4598793fe22c8c9e45114b61ef6221d7b1e6f258`; its advance since the
common ancestor touched no scoped C++ graph/DT00D/data-structures backlog
paths. No `Graph` or `ConcurrentGraph` consumer API is changed.

The package-owned driver builds identical deterministic edge vectors for
adjacency-list and adjacency-matrix owners before timing. Independent fixture
and weight-update state supplies expected node/edge/weight checksums; agreement
between two implementations alone is insufficient. See DT00D for fixed
sizes, densities, workloads, warmup, repetitions, and evidence limits.

## Local gates and observations

The unchanged `code/packages/cpp/graph/BUILD` ran all 46 Linux shell
commands with `CXX=g++-14` and exited 0 (log SHA-256
`321643ff4fa4055f1e6deee8670141c222a650cd40cd6da09b7b2a16fcf3e324`).
Its final ConcurrentGraph suite reported 3,137 checks and 0 failures; the
earlier graph suites, independent histories, replayable fuzzers, copied-header
consumers, and negative controls also passed. The benchmark is opt-in and is
not part of `BUILD`.

The benchmark compiled with `g++-14` under `-std=c++17 -O2 -Wall -Wextra
-Werror -pedantic-errors -pthread`. Its fixture self-check and deliberately
wrong expected-checksum control passed. A single-case replay and an invalid
selector exit were also checked. The first 48-row run overlapped `BUILD` and
was discarded as timing evidence; the checked-in artifact is from a separate
run after `BUILD` exited. Each sample batch verifies independent expected topology,
weights, changed post-write digest, read contribution, and untimed reset.

The observed host is Linux 6.18.64 x86_64, AMD EPYC 9V74 80-Core Processor,
with five CPUs exposed to this container and GCC 14.2.0; timing uses
`std::chrono::steady_clock`. `perf` is unavailable and no PMU counters or
cache-miss measurements were collected. The artifact reports owner setup
time outside measured batches, all eleven raw samples per case, and median,
Tukey quartiles/IQR, minimum, and maximum in nanoseconds per operation.

The checked-in raw artifact is
`code/packages/cpp/graph/verification/concurrent_measure/measurement-linux-amd-epyc-9v74-gcc14.csv`
(SHA-256 `3f74c928d41ae8f2c57d6475b1f9bffb33352f9b28e140109ba26b7523f0e206`).
The clean runner exited 0 with self-check and checksum-mutant controls passing.
Independent parsing found exactly 48 unique rows: six fixture shapes times two
representations times four workloads. Every row contains 11 finite positive
samples; recomputed median/quartiles/IQR/min/max match the saved summaries.
Paired list/matrix fixture and final digests match; write and mix final
digests differ from their fixture digests, while snapshot final digests match.
The 192-node dense owner setup cost, excluded from batch timing, was 38.942 s
for the list and 10.802 s for the matrix on this run.

For illustration, 192-node dense clone-and-swap write medians were
11,628,587.52 ns/op (list, IQR 2,307,451.45) and 2,753,338.91 ns/op
(matrix, IQR 1,378,536.63). Detached-snapshot medians were
11,792,638.59 ns/op (list, IQR 8,906,131.36) and 1,918,467.33 ns/op
(matrix, IQR 319,424.90). For the 64-node sparse write, medians were
11,457.84 ns/op (list, IQR 5,715.64) and 20,048.65 ns/op (matrix,
IQR 6,395.06). The full CSV supplies the other cases and all raw samples;
these differences describe this one run only.

The repository source boundary `sync-boundary --check` passed. Corpus
validation reported `status=valid`, 210 cases, and 328 validated files.
Scoped and global doc-shard checks passed; the new ranked shard is the only
changelog representation committed. A disposable full checkout at commit
`c7e6769b18522627a1b4ce00091328adade8320f` had tree
`5ce19464a24b9a5d9afcc113ce2afd033d697922`. Only this receipt's plan
account was added afterward; source, artifact, and changed-path selection
are byte-identical to that simulated tree.
The normal, validated Go build-tool command
`-root /workspace/cpp-concurrent-measure-sim -diff-base
1d524b9702408f3960be927e66d2cb2d77c784cb -detect-languages
-emit-plan /dev/shm/cpp-concurrent-measure-plan.json` exited 0. Its plan
(SHA-256 `52c6876bfdbc76aafdbc10d283a449eb3e4aa3c6159edb21c170f1541a2bb21e`)
discovered 6,534 packages and selected two affected packages (`cpp/graph`
and its `c/iso-harness` prerequisite) for seven changed paths. All 33
special CI jobs were false, including neural-framework conformance, Windows
recipes, and neutral/Java/Kotlin/Dart build-tool conformance. This is the
feature-only diff from the spec amendment; it does not describe a combined
diff from current `origin/main` that includes earlier selector changes.
Independent correctness and security review passed at exact staged tree
`6a1318d827d85898bae555d1c5452a5c1e847820`, including a fresh
recalculation of all 48 raw rows and byte comparison with the clean run.
Remote upload and its CI-S19 history scan remain pending.

The measured times are descriptive for the named host and flags. They are
not a CPU-cache, fairness, starvation, general speedup, or SAT proof. Native
Windows, hosted CI, public release, PR, and merge are not claimed.
