# C++ synchronized graph owner current-stack verification

## Source and contract

This opt-in C++17 `ConcurrentGraph` feature is stacked on the durable C++
iterator warehouse parent
`warehouse/cpp-graph-iterators-latest-main@b0384e81815f561c239f0bdac2d934dee057ce6e`
with `graph.hpp` blob `ac3cc30368a2d11854a17e2a20835380f36a7f3a`.
As checked via `ls-remote`, main was
`bbf68090edf07ea52df9b57d95dd47712d6d59c9`. The spec was committed
first at `562669710fcfb12d897653b2cd0d22a7df43097f` and the legacy
C++ changelog was separately sharded byte-exactly at
`c100df8026b1aeb1241b6dd10843e9a862193357` (original and rendered
SHA256 `2892d49503a1a50b67d5b0e53cc3f2f6f580088fcce5d00244438bfba74e2bd9`).
The separately reviewed neural-conformance selector fix
`warehouse/neural-conformance-direct-path-cpp-stack@f9f3be2877988729c0e93c8e2bbe5f9a3bbb3e7b`
was then transplanted as its own commit `32e7b515256dce9c8f6a19d4a156e5cfc67dccd9`;
the four changed blobs match that remote source exactly. This keeps the
reviewed spec and migration commits intact before the feature.
The `Graph` and existing algorithm/iterator headers remain unchanged.

Copied `ConcurrentGraph` handles share a private `shared_ptr<State>` and
`shared_mutex`; reads return owned values, writes clone the whole graph and
commit by no-throw pointer swap, and `snapshot()` returns a detached `Graph`.
The wrapper's lazy ranges capture snapshots; no live iterator escapes. Inputs
are by-value before guard acquisition, and no public user callback executes
under a guard. Exceptions during candidate copy/mutation preserve owner
state. This writes an extra O(V+E) copy for adjacency lists and O(V²) copy
for matrices, plus properties; `shared_mutex` fairness is unspecified.
Concurrent use of separate copied handles is supported; as with other C++
objects, destroying or reassigning the same handle object concurrently with
a call on that object is outside the contract.

## Bounded verification

`tests/concurrent_graph_test.cpp` uses an independent node-set/canonical-edge
map model. For each representation it checks 256 replayable byte-generated
four-call histories with four real OS threads. A condition-variable barrier
waits for all four workers before release; atomic invocation/response stamps
constrain enumeration of at most 24 serial orders. A separate two-thread
staggered history creates a response-before-invocation edge, and a flipped
response mutant is rejected. The private friend probe adds a node to a
temporary candidate and then throws before commit; both copied handles still
see the prior owner state. Unit controls cover copied-handle sharing,
reentrant `std::string` conversion before lock acquisition, zero-weight
self-loops, property snapshot isolation, missing-edge errors, and detached
lazy BFS/DFS ranges. A command-line byte argument replays one history in both
representations.

The corrected strict GCC 14.2 C++17 test runner passes 3,137 checks with zero
failures; the GCC ThreadSanitizer run of the full 512 four-thread histories
also passes 3,137 checks with zero failures. A copied-public-header external
`-pthread` consumer compiles and runs. On the frozen corrected package source,
`CXX=g++-14 bash -e ./BUILD` executes all 46 Linux shell commands successfully:
the existing graph algorithm/iterator suites and their 20,000-input replay
scripts pass, followed by the new concurrent 3,137-check suite. `BUILD_windows`
contains 12 PowerShell commands including the new runner; their order was
inspected on Linux, not executed on Windows. The scoped and global compiled
doc-shard checks pass; the feature shard has rank 00190. The repository
`sync-boundary --check` passes, the non-execution corpus is valid at 210 cases
and 328 files, and Go 1.26.1 `go test ./internal/cigates` passes on the
transplanted selector source. No other build-tool implementation was executed.

A disposable full checkout at feature simulation tree
`dc70380449043e220a90a513274d97716999e313` ran the Go 1.26.1 build
tool with normal BUILD-file validation. The incremental diff from selector
commit `32e7b515` changed 13 paths and selected two affected packages
(`c/iso-harness`, `cpp/graph`); only `build-windows-recipes` was selected
among special jobs. `neural-framework-conformance` and neutral/optional
Java/Kotlin/Dart build-tool conformance were false. Before the selector fix,
the same graph change incorrectly selected neural conformance through the
`c/iso-harness` prerequisite package clause; the separate selector branch
removes that clause and adds a regression test. The combined branch diff from
main `bbf68090` changes 689 paths and selects 26 affected packages and all
33 special jobs, because a `ci-gates.json` self-change deliberately triggers
full gate validation once. That combined plan is not the incremental graph
plan and must not be described as a low-CI-load release. The simulation tree
precedes receipt/backlog evidence-only changes; package runtime/test source
and selected paths are unchanged. A plan selects jobs; it does not execute
their BUILD commands or hosted CI.

Independent exact-tree correctness and security review passed at staged tree
`28d3f3fff3ab1a00eb833cf35b5f72643018504c`. This sentence is the only
post-review change before the finishing feature commit; remote verification
remains pending.

The model checker enumerates at most 4! sequential orders for each bounded
history, including real-time precedence. This is finite trace evidence,
not a global linearizability/race-freedom/starvation/deadlock proof. Direct
enumeration replaces a SAT encoding of the same small orders; no solver proof
is claimed. Native Windows, hosted CI, publication, PR and merge are not
claimed here.
