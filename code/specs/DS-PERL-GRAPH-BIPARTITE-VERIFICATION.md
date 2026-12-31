# DS Perl Graph bipartite query verification

Issue: [#24457](https://github.com/adhithyan15/coding-adventures/issues/24457). Base: `main@84a090452911de0181f69076252d0c4aeee325c2`.

## Source contract

The package's public `CodingAdventures::Graph` object has adjacency-list and adjacency-matrix representations, string node keys, `nodes`, `neighbors`, and `has_cycle`, but no bipartite query (`Graph.pm@17323d7ac42ec84c471abed48a08529883da3524`). Existing `t/01-basic.t@c2f05691858b39aab7f191f4abd62fcbf6bc9c23` exercises traversal and cycle behavior. `BUILD@39e141089c8e79e92ee68011da2147fcd82adefe` installs test dependencies and runs `prove -l -v t/`. The monolithic `CHANGELOG.md@0e2b1cf00884e0edabe8fbadc3e2acf6c136bfda` requires a separate byte-exact migration before a new entry.

Add `is_bipartite` as a read-only Boolean query on the existing object. It colors every connected component, returns true for an empty graph, isolated nodes, zero-weight paths and even cycles, and false for a self-loop or an odd cycle in any component. The node identity is Perl's existing string hash-key identity, including false-looking keys such as `"0"` and `""`; edge presence is determined by `neighbors`, never by weight truthiness. Use an iterative FIFO with an index cursor so a deep path does not recurse or repeatedly shift an array. Mark colors when enqueuing. Preserve both representations and propagate unexpected lookup failure instead of converting it to a plausible result. For adjacency lists the bound includes sorted-neighbor cost; matrix neighbor lookup scans its row, so do not claim unconditional O(V+E) for both representations.

## Independent verification

- Unit cases for both representations: empty, singleton, string-key identity, zero-weight edge, even and odd cycles, self-loop, disconnected odd component, removal/re-addition, and read-only node/edge/property snapshots.
- A finite assignment oracle independently enumerates all two-color functions for every undirected edge subset, including loops, on at most four vertices (1,099 edge subsets total over sizes zero through four). It must not call production traversal or derive its expected answer from production color state.
- Seeded add/remove replay maintains a separate canonical edge set and labels. The same acceptance predicate compares production results against the independent oracle and rejects a fabricated wrong Boolean on a concrete odd cycle. Failures print seed, operation history, representation, and step for replay.
- A bounded deep path demonstrates iterative behavior in both representations where feasible. Keep matrix path size bounded by its quadratic storage and test a substantially deeper list path. A copied installed-module consumer executes from outside the source tree. Run official Perl/CPAN `prove` and package coverage when feasible; disclose any unavailable coverage instrumentation.
- Optional Z3 checks may compare only the finite coloring model with the independent oracle. They do not prove the Perl code or unbounded graphs. Record exact bounds, commands, versions, and executed results.

## Documentation and release boundary

First migrate the old changelog to `CHANGELOG.d` in a separate commit with a registered `DOC_SHARD_PLANS` entry (`headingLevel: 2`, newest first). Prove the generated render is byte-for-byte the pinned monolith, inspect all readers of the flat file, and ignore only the generated local `CHANGELOG.md`. Add exact per-plan small-document floor and Human Languages Books append-only shard glob/tracked-monolith guard, with a clean merge against queued guard #24451 and relevant graph registry heads. Run the complete doc-shard Vitest suite on a synthetic guard-plus-feature tree; a package-specific check alone is insufficient. The feature then adds a separate free rank, README detail, tests, and source. Audit ranks against main and relevant warehouse/PR refs.

Run package BUILD/consumer, compiled doc-shard check/render, CI-S20 with its tests and baseline treatment, sync-boundary, corpus validation, P0 corpus-fix integration, and validated normal plans on exact source and receipt trees. Inspect special jobs including optional Java/Kotlin/Dart build-tool ports and state measured cost without inference from package closure alone. Obtain independent exact-tree/security review and CI-S19 scan/private/trigger/open-PR/preflight on the pushed exact SHA. The designated parent `/root/ts_hashset_delivery` alone posts the reviewed `queue-request v1`; the coordinator admits the PR. Queue after #24451 and any measured corpus dependency. Hosted CI and unexecuted platform checks remain pending until observed.

The recursive `has_cycle` helper is a separate source-backed depth risk. This item does not alter it or claim an observed failure without a bounded reproduction.
