# Data structures and measurement delivery backlog

Data structures lead this learning track. Complete each structure's language
packages with its interfaces, bounds, independent validation, examples and
microbenchmarks. Warrant is optional integration. The CPU simulator remains
later work; real-machine experiments can teach locality and allocation now.

## Delivery loop

1. Reconcile the active PR and this backlog, then prioritize by correctness,
   dependencies, learning value and package parity. Record the selected item.
2. Implement one bounded item, with the specification committed first. Keep
   newly discovered work in this backlog rather than silently adding it.
3. Run relevant tests, property/fuzz checks, packaging and independent security
   review. Before pushing a new or changed package root, run
   `python3 -B code/scripts/build_tool_conformance.py sync-boundary --check`;
   if it reports drift, run `python3 -B code/scripts/build_tool_conformance.py
   sync-boundary`, review the generated diff, and include it in the same PR.
   Open a **ready PR**, never a draft PR.
4. Watch that PR's current head. Fix CI failures and merge conflicts; missing
   checks are pending. Enable auto-merge when required checks are healthy.
5. Verify the merge, record evidence, clean up only that item's worktree, then
   reprioritize before selecting the next item.

Existing microbenchmark PRs are a carryover queue, not permission to open more
parallel implementation PRs. Their fixes continue alongside the first data
structure. No recurring automation or additional chat is required for this loop.
Build/test tools such as Busted and LuaRocks run in a CLI with captured output.

## Current selection

**MB02-TS-RANK: TypeScript rank-statistics foundation.** The checked C++17
heap and installable package merged as #20203 at
`c306485de4cda14b07bae49c2d3a8a7a535e6374` (source `16b3c8da9f0d32b18cc16e99fe4afbcf59019693`). Go heap #20121,
Python heap #20126, Rust heap core #20150, graph weights #20140, and TypeScript
heap #20195 are merged; TypeScript merged at
`900b065ee1134e758321660f741afb673a17fe2d`. The Rust paired benchmark remains
separate and incomplete until its shared Rust collector work is delivered.
This selected microbenchmark item is only the pure TypeScript rank-statistics
package, exact validation, fixture input registration, and external tarball
consumer. It adds no collector, clock, Warrant integration, or benchmark timing
claim. A merged source package is not evidence of registry publication. The
next heap lane is not selected by this microbenchmark item; reprioritize after
it is complete.

Each lane below is a separate future work item and ready PR. Reconsider the
order after each merge; a correctness failure in the active item takes priority.

| Order | Item | Deliverable | State |
|---|---|---|---|
| 1 | DS-H-GO | Go heap interfaces, checked bounds, stateful model/property/fuzz tests, usage lesson, paired heap-build benchmark and publishable package metadata. | Merged #20121 at `4ad9ec27f4fc00bffb34ee83817f5c84bb8dd399` |
| 2 | DS-H-PY | Python heap profile, checked bounds, replayable standard-library state-model histories, corrected heap trace and complexity claims, and package evidence. | Merged #20126 at `1db91bb7c989448425fc246f71050452b357bb05` |
| 3 | DS-H-RS | Rust heap profile, checked growth/construction, release validation and independent histories. | Core merged #20150 at `6d02c654fea328c87fcfea22b1149905e7f0c745`; paired benchmark remains held on shared collector #20073 |
| 4 | DS-H-TS | TypeScript checked bounded heaps with legacy compatibility, bounded iterator construction, model tests, package installation and direct consumer builds. | Merged #20195 at `900b065ee1134e758321660f741afb673a17fe2d`; paired benchmark is a separate held collector-dependent item. |
| 5 | DS-H-CPP | C++ heap bounds, ownership/exception profile, installable package, and independent model validation. | Merged #20203 at `c306485de4cda14b07bae49c2d3a8a7a535e6374`; paired benchmark remains separate and held on the shared collector and capability approval. |
| 6 | DS-H-JAVA | Java heap contract, model validation and operation benchmark. | Queued |
| 7 | DS-H-KOTLIN | Kotlin heap contract, model validation and operation benchmark. | Queued |
| 8 | DS-H-CS | C# heap contract, model validation and operation benchmark. | Queued |
| 9 | DS-H-FS | F# heap contract, model validation and operation benchmark. | Queued |
| 10 | DS-H-C | C heap with checked sizes/allocation/ownership and operation benchmark. | Queued |
| 11 | DS-H-SWIFT | Swift heap contract, model validation and operation benchmark. | Queued |
| 12 | DS-H-DART | Dart heap contract, VM/Node model validation and operation benchmark. | Queued |
| 13 | DS-H-ELIXIR | Elixir heap contract, persistent-state validation and operation benchmark. | Queued |
| 14 | DS-H-RUBY | Ruby heap contract, model validation and operation benchmark. | Queued |
| 15 | DS-H-LUA | Lua heap contract, native/runtime validation and operation benchmark. | Queued |
| 16 | DS-H-PERL | Perl heap contract, runtime validation and operation benchmark. | Queued |
| 17 | DS-H-HASKELL | Haskell heap contract, persistent-state validation and operation benchmark. | Queued |
| 18 | DS-H-OCAML | OCaml heap contract, model validation and operation benchmark. | Queued |
| 19 | DS-H-MOSAIC | Establish actual guest data/operation capability before implementing a Mosaic heap package and benchmark. | Capability audit required |
| 20 | DS-H-STARLARK | Establish actual VM data/operation capability before a Starlark heap package and benchmark. | Capability audit required |
| 21 | DS-H-TWIG | Establish actual VM data/operation capability before a Twig heap package and benchmark. | Capability audit required |
| 22 | DS-H-WASM | Specify linear-memory heap ownership/bounds and guest benchmark boundary. | Capability audit required |

Guest capability work must be explicit; a Rust implementation behind a host
adapter is not an independently implemented guest heap. Presence of an existing
package is not evidence that its API, validation or publication is complete.

## Structure and teaching queue

After the heap parity milestone, prioritize array/growth foundations, linked
lists, stacks/queues, hash maps/sets, trees/tries, graphs and range structures.
Audit existing packages before adding replacements. Each structure includes:

- A host-language interface/profile, invariants, error precedence, ownership,
  limits and compatibility decisions.
- Independent models checked after every operation, finite enumerations with
  declared bounds, seeded longer histories, shrinking/replay where supported,
  fuzzing and selected negative controls. State precisely what each establishes.
- A separately publishable package with installed-consumer evidence and the
  relevant per-language paired benchmark. Timing thresholds remain advisory.
- A small worked application. The user supplies LeetCode problems; explain the
  solution here before implementing it across the completed language packages.
- Interactive GitHub Pages operations and traces, including iteration/work
  counts, costs and runtime observations. Plan the shared trace contract and
  accessibility before choosing a visualization implementation.

## Discovered work and carryover

| Item | Priority | Evidence and next action |
|---|---|---|
| MB-CLOSE | P0 carryover | The benchmark collector/profile/carry work remains separate from pure rank-statistics packages. At the last verified review, First #20073 was held on profile completeness, hardware-key owner approval, and an observed Ubuntu `strace` `PTRACE_LISTEN`/`EIO` CI failure; auto-merge was off. Eight newer frozen platform/profile/native/coverage/guest carries remained unpublished pending validation. Recheck live heads, gates and the real approval route; local package tests do not establish hosted CI or owner approval. |
| MB02-TS-RANK | P1 foundation | Selected after CPP #20203 merged. Implement only the pure TypeScript median/interval package, exact input and rank validation, canonical fixture registration, and offline installed-tarball consumer. Preserve the held collector/profile boundary; no timer, driver, Warrant integration, registry publication, or cache claim. See [VER07c TypeScript profile](VER07c-rank-statistics.md#typescript-package-profile). |
| MB-VOS | P0 metadata | The canonical VOS/source-input boundary repair was delivered upstream in #20069. Our #20178 repair was closed unmerged as superseded after source equivalence was verified. A bounded Ruff ISC004/doc follow-up remained; do not revive the superseded branch or conflate it with heap implementation. |
| MB-API | P2 follow-up | Consider a shared strict Go report-reader API only if another production consumer needs one; keep per-program replay parsers out of individual demos. |
| MB-META | P0 correctness | The generic workload contract exposed blank/NUL/Unicode inconsistencies in native readers. The coordinator reports the bounded fixes and independent review complete; unchanged reports still need to replay on each affected current PR head before closure. |
| MB-LESSONP0 | P0 hygiene | A tracked lesson title slug diverged from its filename. The coordinator reports the root correction complete; verify shard validation on each current PR head before closure. |
| MB-WIN-C | P0 CI | The C PowerShell install check previously stopped on expected native stderr before checking its exit code. The coordinator reports the harness repair and real Windows BUILD run complete; confirm the result is present on the current PR head. |
| MB-PLAN | P1 validation | A new downstream consumer can be orphaned from planner discovery even while a named BUILD passes. Structures added an explicit exclusion for the consumer whose coverage is supplied by named BUILD fixtures; the full planner passed with the fixture present. Keep its recorded reason and fixture evidence together if the registry changes. |
| MB-COVER | P2 evidence | Refresh coverage for changed workload-reader sources; retain historical source hashes until remeasurement. |
| DS-GRAPH-EDGES-SELFLOOP | **DONE / MERGED** in #23793. Matrix `Graph.edges()` iterates the diagonal, and both representations expose self-loops through weighted neighbors and edge enumeration. |
| DS-GRAPH-GO-ARTICULATION-POINTS | **DONE / MERGED** in #23930 at `e0054da`. Sorted cut-vertex queries for both representations use Tarjan low-link traversal and the root-child rule. K5 vertex-deletion/component-count oracle, deterministic replay, deep-chain case, and consumer evidence are recorded in the [verification receipt](DS-GRAPH-GO-ARTICULATION-POINTS-VERIFICATION.md). |
| DS-GRAPH-GO-BRIDGES | **DONE / MERGED** in #23926 at `6b6203e1`. Deterministic Bridges for both representations; bounded edge-deletion oracle, replayable fuzz, consumer evidence, and independent review are recorded in its verification receipt. |
| DS-GRAPH-CPP-SHORTEST-WEIGHTS | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-shortest-path-latest-main@ad7c600d24e16ce5abdffc758c2575112c063675` | Current-main restack of the reviewed C++ `shortest_path` finite/nonnegative stored-weight precondition, including disconnected edges and endpoint shortcuts. The [verification receipt](DS-GRAPH-CPP-SHORTEST-PATH-WEIGHT-CURRENT-MAIN-VERIFICATION.md) records bounded model, replay, copied-header consumer, mutation and sanitizer gates. No merge or publication claim. |
| DS-GRAPH-CPP-SHORTEST-OVERFLOW | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-shortest-path-latest-main@ad7c600d24e16ce5abdffc758c2575112c063675` | Additive `shortest_path_with_overflow` distinguishes connected all-overflow routes from missing/disconnected queries while preserving the legacy vector API and finite-alternative behavior. The [verification receipt](DS-GRAPH-CPP-SHORTEST-PATH-OVERFLOW-CURRENT-MAIN-VERIFICATION.md) records the independent binary64 model, replay, consumer, mutant and sanitizer gates. No SAT proof or merge claim. |
| DS-GRAPH-CPP-VERTEX-CONNECTIVITY | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-vertex-connectivity-latest-main@a1e7c932c77a3b7f2e85d2d06f96aaa551478bd1` | Standalone `vertex_connectivity(const Graph&)` header extracted from reviewed `codex/cpp-graph-vertex-connectivity-current-main@617f37348e431a90c9e8b891a7f046d6e0fe16d2` onto the durable C++ shortest-path stack, without the unmerged predecessor graph algorithms. The [verification receipt](DS-GRAPH-CPP-VERTEX-CONNECTIVITY-CURRENT-MAIN-VERIFICATION.md) records independent vertex-removal/BFS model, replay, copied-header consumer, mutants and sanitizer gates; no merge or publication claim. |
| DS-GRAPH-CPP-EDGE-CONNECTIVITY | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-edge-connectivity-latest-main@867dcb707e02e37489a800d6eca4d86849b417be` | Standalone `edge_connectivity(const Graph&)` extracted from reviewed `codex/cpp-graph-edge-connectivity-current-main@b83629ab7d28bccc57c7c7e8562a45e6bd54247d` onto the durable C++ vertex/shortest stack, without unmerged BCC/predecessor algorithms. The [verification receipt](DS-GRAPH-CPP-EDGE-CONNECTIVITY-CURRENT-STACK-VERIFICATION.md) records independent anchored-cut model, replay, copied-header consumer, mutants and sanitizer gates; no merge or publication claim. |
| DS-GRAPH-CPP-BICONNECTED-COMPONENTS | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-biconnected-components-latest-main@3d33d4f44ed31c4a7f41109fd16be0282e0e37e8` | Standalone `biconnected_components(const Graph&)` extracted from reviewed `codex/cpp-graph-biconnected-components-current-main@85ff5f3a6f9f62dd2bc20ec46148ad7eaf1406ff` onto the durable C++ edge/vertex/shortest stack, without replaying unmerged predecessor algorithms. The [verification receipt](DS-GRAPH-CPP-BICONNECTED-COMPONENTS-CURRENT-STACK-VERIFICATION.md) records the independent cycle co-occurrence model, replay, copied-header consumer, mutants and sanitizer gates; no merge or publication claim. |
| DS-GRAPH-CPP-BRIDGES | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-bridges-latest-main@218d50466ba03b4ed5308459f5b1162af272d1bd` | Standalone iterative `bridges(const Graph&)` extracted from reviewed `codex/cpp-graph-bridges-current-main@fd5c0ab4f3803249c97bdc77f9a240921de1b708` onto the durable C++ BCC/edge/vertex/shortest stack, without replaying unmerged predecessor algorithms. The [verification receipt](DS-GRAPH-CPP-BRIDGES-CURRENT-STACK-VERIFICATION.md) records edge-removal model, 30,000-node chain, copied-header consumer, actual mutants and sanitizer gates; no merge or publication claim. |
| DS-GRAPH-CPP-TWO-EDGE-COMPONENTS | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-two-edge-components-latest-main@72f16d762e96bd60dd65bf340330b583e93877ac` | Standalone `two_edge_connected_components(const Graph&)` extracted from reviewed `codex/cpp-graph-two-edge-components-current-main@69b94af0f9db7e4402812f7e021a06dd032f4ed1` onto the durable C++ Bridges/BCC/edge/vertex/shortest stack, without replaying unmerged predecessor algorithms. The [verification receipt](DS-GRAPH-CPP-TWO-EDGE-COMPONENTS-CURRENT-STACK-VERIFICATION.md) records independent pairwise edge-deletion model, 30,000-node path, copied-header consumer, actual mutants and sanitizer gates; no merge or publication claim. |
| DS-GRAPH-CPP-EULERIAN-TRAIL | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-eulerian-trail-latest-main@6359f9a930c32d379541cd484ad645bc3bf752b6` | Standalone `eulerian_trail(const Graph&)` extracted from reviewed feature `ba0bfb970aedc11d10044d00fde85d9d6a12d6d8` onto the durable C++ two-edge/Bridges/BCC/edge/vertex/shortest stack, without replaying unrelated ancestry. The [verification receipt](DS-GRAPH-CPP-EULERIAN-TRAIL-CURRENT-STACK-VERIFICATION.md) records independent edge-ID walk and route oracles, a 30,000-node path, copied-header consumer, executed mutants, and sanitizer replay; no merge or publication claim. |
| DS-GRAPH-CPP-BIPARTITE | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-bipartite-latest-main@49ed65bf5a41c8b4bc2a3ea2a3f4d003ee8b64da` | Standalone `is_bipartite(const Graph&)` extracted from reviewed feature `8155d0d820d029422c50e2b47206a73b434250b5` onto the durable C++ Eulerian/two-edge/Bridges/BCC/edge/vertex/shortest stack, without replaying unrelated ancestry. The [verification receipt](DS-GRAPH-CPP-BIPARTITE-CURRENT-STACK-VERIFICATION.md) records exhaustive color assignments, seeded parity-DSU model, 30,000-node path, copied-header consumer, executed loop/same-color mutants, and sanitizer replay; no merge or publication claim. |
| DS-GRAPH-CPP-ARTICULATION-POINTS | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-articulation-points-latest-main@ed3fb261e52739446f8df0e761eac3240881aa05` | Standalone iterative `articulation_points(const Graph&)` extracted from reviewed feature `95cedc267c9e9fe6e28dd07d219436b03e1b4494` onto the durable C++ bipartite/Eulerian/two-edge/Bridges/BCC/edge/vertex/shortest stack, without replaying unrelated ancestry. The [verification receipt](DS-GRAPH-CPP-ARTICULATION-POINTS-CURRENT-STACK-VERIFICATION.md) records an independent vertex-removal model, 30,000-node path, copied-header consumer, executed root/threshold mutants and sanitizer replay; no merge or publication claim. |
| DS-GRAPH-CPP-LAZY-TRAVERSAL-RANGES | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-graph-iterators-latest-main@b0384e81815f561c239f0bdac2d934dee057ce6e` (feature `8b11e2369d1cbacfda0ff25d4331b6f0fb381017`) | Additive `bfs_range` / `dfs_range` from reviewed feature `20d2c52d7f81b466ff9b91dc27c49d5e17cb4338` onto the durable C++ articulation/bipartite/Eulerian graph stack, without replaying unrelated ancestry or changing eager APIs. The [verification receipt](DS-GRAPH-CPP-LAZY-TRAVERSAL-RANGES-CURRENT-STACK-VERIFICATION.md) records exhaustive topology/start traversal parity, independent reachability, cursor/snapshot controls, copied-header consumer, actual DFS-order mutant and sanitizer replay; no merge or publication claim. |
| DS-GRAPH-CPP-CONCURRENT-OWNER | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-concurrent-graph-latest-main@17dbb8094491f6032994750222be5ed37bfd3be3` (independently verified implementation, selector transplant parent `32e7b515256dce9c8f6a19d4a156e5cfc67dccd9`) | Opt-in C++17 `ConcurrentGraph` synchronized owner with copied-handle sharing, detached snapshots/lazy traversal ranges, clone-and-swap write exception guarantee, bounded independent thread histories and replayable fuzz. See the [verification receipt](DS-GRAPH-CPP-CONCURRENT-OWNER-CURRENT-STACK-VERIFICATION.md); no merge or publication claim. |
| DS-GRAPH-CPP-CONCURRENT-MEASURE | **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/cpp-concurrent-measure-latest-main@00de6bda7679f887cfe8ddea0d2ff24af16fd3de` | Independently reviewed package-owned list/matrix measurement has 48 deterministic shape/workload rows and eleven raw samples per row on one Linux/GCC host. The [verification receipt](DS-GRAPH-CPP-CONCURRENT-MEASURE-CURRENT-STACK-VERIFICATION.md) bounds timings to this run; CPU-cache misses, allocation counts, fairness, general speedup, hosted CI, and merge remain unmeasured or unclaimed. |
| CI-NEURAL-CONFORMANCE-REVERSE-CLOSURE | **DURABLE WAREHOUSE FIX; PR HELD** at `warehouse/neural-conformance-direct-path-cpp-stack@f9f3be2877988729c0e93c8e2bbe5f9a3bbb3e7b` | The original C++ graph plan selected `neural-framework-conformance` through affected `c/iso-harness` prerequisite closure. The separately reviewed selector fix removes that package clause, retains direct source paths, and adds a regression. The fixed graph-only plan selects Windows recipes but not neural conformance; the combined main diff still self-selects all gates once because the registry itself changes. No merge or hosted CI claim. |
| DS-GRAPH-GO-EDGES-PARITY | **READY FOR CURRENT-MAIN RESTACK** from `codex/go-edges-parity@6bfaaab683f3964d2d99601834732e6d1cf8fc65`. Canonicalizes finite matrix edge endpoints to match list output; independent endpoint-order evidence is in its receipt. Non-finite-weight ordering remains a separate deferred follow-up. |
| DS-GRAPH-GO-MSF | **DONE / MERGED** in #23935 at `a0cc54b5`. Independent Go minimum spanning forest implementation; bounded oracle and evidence are recorded in its verification receipt. |
| DS-GRAPH-LANGUAGE-PARITY | P2 profile | DT00 now names the Python compatibility exception to the portable finite/nonnegative domain. Audit each language's actual Graph/MST behavior before harmonizing domains; this Python-only change does not establish cross-language parity. |
| DS-GRAPH-PATH-SUM-RANGE | P2 numeric | TypeScript candidate specifies `RangeError` when endpoints are present, a topological route exists, and every route sum overflows to `Infinity`; a finite alternative still wins, while disconnected/missing endpoints return `[]` and same-node returns `[node]`. Tests exercise both graph representations and exhaustively model all 27 three-node assignments from `{absent, 1, Number.MAX_VALUE}`. The independent oracle builds its own adjacency maps directly from each assignment, enumerates simple routes, and computes expected reachability and costs without graph neighbor APIs. Finite binary64 rounding remains in scope. An exact bounded SAT/SMT encoding is feasible with IEEE-754 binary64 floating-point theory, but no Z3/CVC5 solver is installed here; the small model is exhaustively enumerated instead, so no SAT/global-proof claim is made. |
| DS-GRAPH-PY-MATRIX-ZERO-WEIGHT | **DONE / MERGED** in #23884 at `e75046b7c5bcb1495150580b219af3fc37c83d26`. Python matrix presence is stored separately from edge weight; zero-weight lookup/enumeration/neighbors, self-loop parity, safe loop removal, and equal-`repr` endpoint handling are covered. Exhaustive 729 three-node states and a deterministic 2,048-action corpus passed; see [verification receipt](DS-GRAPH-PY-MATRIX-PARITY-CURRENT-MAIN-VERIFICATION.md). |
| DS-GRAPH-PY-MSF | **DONE / MERGED** in #23922 at `274dc0ed30615b31b807bce65355cc7397d58ea5`. Deterministic minimum spanning forest results preserve the connected-only MST API; exact-source gates passed and hosted CI passed before squash merge. Full bounded evidence and limitations: [verification receipt](DS-GRAPH-PY-MINIMUM-SPANNING-FOREST-VERIFICATION.md). |
| DS-GRAPH-RUST-WEIGHTS | P1 local verification | Rust profile in [DT00-rust-shortest-path-profile.md](DT00-rust-shortest-path-profile.md) specifies checked query-time invalid-weight handling without changing `GraphError`, `shortest_path` or WASM signatures; implement after the spec commit with both-representation tests, replayable property/fuzz evidence, and a bounded SAT feasibility review. Preserve negative finite MST behavior. Keep this Rust lane independent from active Go graph work; overflow and mutation-time rejection remain separate. |
| DS-GRAPH-TS-COVERAGE-SCOPE-NODE24-CURRENT-MAIN-RESTACK | P1 verification — **DONE / MERGED** in #23793 at `19ef7fad40906c66b2cd95bb830472e4bd8bc62b`. It supersedes the older TS coverage-95-only receipt. Node 22 and 24 owner gates, strict NodeNext installed consumer, graph-only source-mapped coverage scope, and parser coverage are recorded in [current-main restack verification](DS-GRAPH-TS-COVERAGE-SCOPE-NODE24-CURRENT-MAIN-RESTACK-VERIFICATION.md). |
| DS-GRAPH-TS-CURRENT-MAIN-COVERAGE-95 | **DONE / target already met on current main** at `5d72e5a554181516adb528699168dd80f05d49ec` (#23919). Exact graph `BUILD` passed 133/133; 98.53% lines / 96.28% branches / 100% functions. Strict NodeNext installed graph + disjoint-set consumer passed. No source/test changes were needed; the historic 95%-coverage item is superseded, not a claim that its old candidate is current. See [live-main coverage verification](DS-GRAPH-TS-CURRENT-MAIN-COVERAGE-95-VERIFICATION.md). |
| DS-GRAPH-TS-OBJECT-LABEL-EDGE-IDENTITY | **DONE / MERGED** in #23961 at `df526bc569a6b75995b136b096d2e726d8f8452f` (PR head `a9ada9c38376bfed25b2cfee2ec2b18e4700faed`). The object-label edge-identity fix is merged; its exact CI and Books workflows passed. |
| DS-GRAPH-WEIGHTS-PY | P1 correctness | Python validation merged in #20140 at `60c3fac1ebb398435223229d63e68d392d177548`, after spec-first commits `23ae623b`, `046c3720` and `3266951c`. It rejects negative/non-finite/too-large-to-convert weights before same-node, missing-endpoint, or search paths, including disconnected edges and self-loops. The bounded simple-path oracle enumerates 729 four-node edge assignments per representation and compares minimum path costs for 1,458 graph/query cases; package acceptance was 145 tests with 96.56% coverage in the full verbose test run and 96.30% in the separate JSON-coverage run on Windows. These results do not imply package publication. The pre-fix audit remains at `outputs/data-structures/graph-negative-weight-audit.json`; source-pinned after-fix child-process evidence is `outputs/data-structures/graph-negative-weight-audit-after-fix-ae2ed75.json`. |
| DS-GRAPH-ZERO-MATRIX | **DONE / MERGED** in #23793. Matrix cells use `null` for absence, so zero-weight edges are representable; the finite nonnegative weight tests include zero on both representations. |
| DS-PUBLISH | P1 per lane | Inventory package manifests, dependency/version policy, registry availability and installed consumers; publication is separate from source presence and PR merge. |
| DS-TRACE | P2 dependency | Define truthful operation/state/work-count traces for interactive GitHub Pages, then ship one accessible heap visualization. |
| DS-CACHE | P2 experiment | Compare representation, branching and working-set choices using controlled equivalent work; do not infer exact cache sizes or PMU events from timing alone. |
| CPU-PIPELINE | Later | Resume pipeline/stall/cache integration after foundational data-structure and measurement work; keep this separate from measured host behavior. |

Python publication remains subject to the repository's `LV-007c` package
publication gate. No package has been published as part of selecting this
work. Go release-adapter support is also absent; record its actual status before
claiming publication parity for that lane.

Before selecting a new item, update this table with new findings and run the
prioritization step again. An item is complete only with its linked PR, relevant
evidence and verified merge; local tests alone do not mark it complete.
