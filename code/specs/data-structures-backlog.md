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
| DS-GRAPH-GO-EDGES-PARITY | P1 correctness — **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/go-graph-edges-parity-latest-main@d04c5d02dd0218e50c74989b1b83401cb4c3a86b` (reviewed implementation commit `33bd1a960b618f4dd70e8ac981e6be53158ce15c`) from main `064c7be0c44106d43486f4045df81a50a93b8515`, preserving reviewed `warehouse/go-graph-edges-parity-restack@a90592cefa1bb848acaa976a48e5748b15e2faed` source/test blobs. Canonical finite matrix endpoint orientation; bounded model/fuzz and external consumer are recorded in the [verification receipt](DS-GRAPH-GO-EDGES-PARITY-CURRENT-MAIN-RESTACK-VERIFICATION.md). Non-finite total ordering is a separate unmerged follow-up; no merge or publication claim. |
| DS-GRAPH-GO-EDGES-NONFINITE-TOTAL-ORDER | P1 correctness — **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/go-graph-nonfinite-latest-main@0e5770a92f954d64bcd67aeb2dfa3ad048d42afe` (reviewed implementation `f15f6361800f27ae2e2bd4980cb7e5c3847f7a02`) on final finite parity `warehouse/go-graph-edges-parity-latest-main@d04c5d02dd0218e50c74989b1b83401cb4c3a86b`, preserving reviewed `warehouse/go-graph-nonfinite-edge-order-restack@d0a6731397e57cff353cfb8eb13491133d2c1f26` source/test blobs. Bitwise total ordering with canonical endpoint ties; public mutation still normalizes signed zero to weight one. See [bounded receipt](DS-GRAPH-GO-EDGES-NONFINITE-RESTACK-VERIFICATION.md). No PR, merge or publication claim. |
| DS-GRAPH-GO-EULERIAN-TRAIL | P1 graph completeness — **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/go-graph-eulerian-latest-main@4f7aa4cdb4d1d8a86820dd9c69f65000952e9052` (reviewed implementation `3edc98bbef63460781451eb01cf82e80d57467da`) on final nonfinite edge-order `warehouse/go-graph-nonfinite-latest-main@0e5770a92f954d64bcd67aeb2dfa3ad048d42afe`. Restacks reviewed Eulerian algorithm/model/fuzz bytes from `warehouse/go-graph-eulerian-edge-order-restack@a858734dca85d52c8aa2ebcb286e9cafbb8e7fd2` while preserving finite/nonfinite Edges and Bridges/ArticulationPoints. K5 raw-edge route oracle, seeded histories, replayable fuzz and external consumer are in the [bounded receipt](DS-GRAPH-GO-EULERIAN-EDGE-ORDER-RESTACK-VERIFICATION.md). No PR, merge or publication claim. |
| DS-GRAPH-GO-HAS-CYCLE-EMPTY-LABEL-SELF-LOOP | P1 correctness — **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/go-graph-cycle-latest-main@6fc47135fed59825cfab4c46ae5ce45bfd678516` (reviewed implementation `bad3bf60c0b962aa82d4ed133c281f83e7eecd0f`) on final Eulerian stack `warehouse/go-graph-eulerian-latest-main@4f7aa4cdb4d1d8a86820dd9c69f65000952e9052`, restacking only the reviewed parent-presence fix from `warehouse/go-graph-cycle-empty-label@f8df1e7600ee8e91ae9e47627c35176fc78cf09a`. Raw-edge DSU K5 exhaustive, seeded histories, replayable fuzz and external consumer are in the [bounded receipt](DS-GRAPH-GO-HAS-CYCLE-EMPTY-LABEL-VERIFICATION.md). No PR, merge or publication claim. |
| DS-GRAPH-GO-MST-NONFINITE-WEIGHT-PRECONDITION | P1 correctness — **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/go-graph-mst-latest-main@ad73e4c85dc0a1b780a3682b7adbffda3163975c` (reviewed implementation `bc0ac95ce1c493515ad5b2386fa86630c5520ab3`) on final cycle stack `warehouse/go-graph-cycle-latest-main@6fc47135fed59825cfab4c46ae5ce45bfd678516`, restacking only the reviewed MST delta from `warehouse/go-graph-mst-edge-order-restack@a7d4a3b5f5d7e401d9d423d5cb26594e32445f14`. Validate all stored weights before trivial-size/connectivity/sort, preserve finite negatives; independent K3 subset oracle, seeded histories, 18 nonfinite precedence controls, replayable fuzz and external consumer are in the [bounded receipt](DS-GRAPH-GO-MST-EDGE-ORDER-RESTACK-VERIFICATION.md). No PR, merge or publication claim. |
| DS-GRAPH-GO-CYCLE-ITERATIVE-DEPTH | P2 robustness — **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/go-graph-depth-latest-main@f1a7b78b0cd71a067ec640f72e471a32020da3ad` (reviewed implementation `601973555cfac7e9f4f546599061078d7724758e`) on final MST stack `warehouse/go-graph-mst-latest-main@ad73e4c85dc0a1b780a3682b7adbffda3163975c`, restacking reviewed frame traversal and 100,000-node list-path regression from `warehouse/go-graph-cycle-depth-edge-order-restack@d7fb37a5872011a97aa79469b3141aa7dc8591b8`. Existing independent K5/seeded DSU model and replayable fuzz remain; see the [bounded receipt](DS-GRAPH-GO-CYCLE-DEPTH-EDGE-ORDER-RESTACK-VERIFICATION.md). No PR, merge or publication claim. |
| DS-GRAPH-GO-INVALID-REPR-CONTRACT | P2 API contract — **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/go-graph-repr-latest-main@5e28bd10781a68e862c79e6767ed4a2b74ca5af6` (reviewed implementation `5c4e7993508db2cfd64dd38949325366f578c4ea`) on final graph depth `warehouse/go-graph-depth-latest-main@f1a7b78b0cd71a067ec640f72e471a32020da3ad`, restacking reviewed `NewChecked` and `ErrInvalidGraphRepr` from `warehouse/go-graph-repr-contract-audit@3121f284aca2a96f8a62a7735fc192b7d2549581` with a bounded generic error for invalid input. Legacy `New` and `NewConcurrentGraph` empty-list and unknown-string matrix fallback remain. See [contract](DS-GRAPH-GO-REPR-CONTRACT.md) and [bounded receipt](DS-GRAPH-GO-REPR-CONTRACT-VERIFICATION.md). No PR, merge or publication claim. |
| DS-GRAPH-GO-CONCURRENT-CHECKED-REPR | P3 additive API — **DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/go-concurrent-repr-latest-main@fab20b5cef0daf5b7c7e0c8e1bf2e7d50a056229` on final security-amended checked repr `warehouse/go-graph-repr-latest-main@5e28bd10781a68e862c79e6767ed4a2b74ca5af6`, restacking only reviewed `NewConcurrentGraphChecked` from stale-stack durable `warehouse/go-concurrent-repr-checked@5a1729f8aedaa996a4afd0d481169ecf1bcd8a2a`. Shares the fixed `NewChecked` sentinel without echoing input, retains legacy fallback, and checks parallel writes/snapshots, fuzz and a race-enabled external consumer; see [bounded receipt](DS-GRAPH-GO-CONCURRENT-REPR-VERIFICATION.md). No merge or publication claim. |
| DS-GRAPH-GO-MSF | **DONE / MERGED** in #23935 at `a0cc54b5`. Independent Go minimum spanning forest implementation; bounded oracle and evidence are recorded in its verification receipt. |
| DS-GRAPH-GO-MSF-ORIENTATION-COMMENT | P3 docs — **DONE ON DURABLE WAREHOUSE BRANCH; PR HELD** at `warehouse/go-graph-msf-comment-latest-main@7c058955f102bb7df67d2b4e2aed4586f70097d2` on final graph stack `warehouse/go-concurrent-repr-latest-main@2a64a151ba57c7e584e3383fcc5f85ff28cb14dc`. The MSF source comment now states that `Graph.Edges()` already canonicalizes endpoints and describes its local normalization as defensive. This is a comment-only correction; no behavior or new verification claim, and no merge/publication claim. |
| DS-GRAPH-LANGUAGE-PARITY | P2 profile | DT00 now names the Python compatibility exception to the portable finite/nonnegative domain. Audit each language's actual Graph/MST behavior before harmonizing domains; this Python-only change does not establish cross-language parity. |
| DS-GRAPH-PATH-SUM-RANGE | P2 numeric | TypeScript candidate specifies `RangeError` when endpoints are present, a topological route exists, and every route sum overflows to `Infinity`; a finite alternative still wins, while disconnected/missing endpoints return `[]` and same-node returns `[node]`. Tests exercise both graph representations and exhaustively model all 27 three-node assignments from `{absent, 1, Number.MAX_VALUE}`. The independent oracle builds its own adjacency maps directly from each assignment, enumerates simple routes, and computes expected reachability and costs without graph neighbor APIs. Finite binary64 rounding remains in scope. An exact bounded SAT/SMT encoding is feasible with IEEE-754 binary64 floating-point theory, but no Z3/CVC5 solver is installed here; the small model is exhaustively enumerated instead, so no SAT/global-proof claim is made. |
| DS-GRAPH-PY-MATRIX-ZERO-WEIGHT | **DONE / MERGED** in #23884 at `e75046b7c5bcb1495150580b219af3fc37c83d26`. Python matrix presence is stored separately from edge weight; zero-weight lookup/enumeration/neighbors, self-loop parity, safe loop removal, and equal-`repr` endpoint handling are covered. Exhaustive 729 three-node states and a deterministic 2,048-action corpus passed; see [verification receipt](DS-GRAPH-PY-MATRIX-PARITY-CURRENT-MAIN-VERIFICATION.md). |
| DS-GRAPH-PY-MSF | **DONE / MERGED** in #23922 at `274dc0ed30615b31b807bce65355cc7397d58ea5`. Deterministic minimum spanning forest results preserve the connected-only MST API; exact-source gates passed and hosted CI passed before squash merge. Full bounded evidence and limitations: [verification receipt](DS-GRAPH-PY-MINIMUM-SPANNING-FOREST-VERIFICATION.md). |
| DS-GRAPH-RUST-WEIGHTS | **DONE / MERGED** in #20222 at `738e724a27fc7a36bafc621b8e9cd868950650b2` (ancestor of current main). Rust `algorithms.rs` blob `e9ee4ef3` adds `try_shortest_path` with global query-time invalid-weight detection; `graph.rs` blob `b3165410` defines `InvalidPathWeight` separately from `GraphError`. Legacy `shortest_path` retains its empty fallback; finite negative MST behavior remains separate. See [Rust profile](DT00-rust-shortest-path-profile.md). Overflow and mutation-time rejection are separate work; this row makes no new verification or registry-publication claim. |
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
