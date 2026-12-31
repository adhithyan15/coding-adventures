# Dart graph bipartite verification receipt

Issue: #24422. Warehouse branch: `warehouse/dart-graph-bipartite-main-ab77`.
Source base: `main@ab771c4b6c56d4a561850690dd9bf23b51b8754e`.
This receipt records local exact-source checks; hosted PR CI and release
preflight remain pending.

## Contract and source

`isBipartite<T>(Graph<T>)` is exported from `lib/graph.dart` and uses an
iterative two-color traversal through the graph's public nodes and neighbors.
It checks every component with Dart map/set label equality, sees zero-weight
edges, rejects self-loops and odd cycles, and does not mutate the graph.
Production is isolated in `lib/src/bipartite.dart`; the explicit test runner
registers a separate `bipartite_test.dart` suite.

The spec-first tree `ad31ba0d0d5ef97a5dad4d434a58386ecc0ba76e` and
byte-exact migration tree `b6a437ca9b0fb9f0210feef4ca4bc0486428305d`
received independent reviews. The latter was committed separately as
`31bd147c04f6b170ab44c93505cb42f9994f8f46`. Its registered rank10/20
shards render the original 598-byte monolith with SHA-256
`2f8a3c5bb403afe1e1e101cbc2921df8938c4ba29e018cba1542f2bf2e4d18d3`.
The only migration diff-check warnings are blank EOF lines required by that
byte identity. The new rank30 heading digest is `6cfb5b47`; no rank collision
was found in main or relevant Dart graph warehouse refs.

## Independent behavior checks

Early source/model tree `8e0374b0c7d6db2f1425ed837a586bc2bddb5d63`
and docs/rank tree `feabcd6a6cb2d273a3a7eb60af9c7eafe8940967`
received independent reviews. An assignment-enumeration oracle checks every
undirected edge subset with loops for up to four vertices, independently of
the production traversal. A 64-history × 32-step seeded add/remove replay
uses separate model edges and records seed/history/step on failure. The same
acceptance predicate rejects a fabricated wrong result. Both representations,
custom equal-hash labels with identical string forms, zero-weight edges,
disconnected components, and a 10,000-edge path were exercised. Read-only
snapshots cover nodes and edges. This is finite and replayable evidence, not
an unbounded correctness or SAT-solver proof.

The official Dart 3.12.2 Linux x64 SDK archive was checked against its
published SHA-256 `28e47b44cf075f36771046c068bb0d174201cf9c7608744aed1cc23204299c2d`
and used with a task-owned pub cache. `dart pub get --offline`,
`dart analyze --fatal-infos`, and the package BUILD runner
`dart run test/graph_test.dart` passed (69 tests, including 11 bipartite
tests; logs SHA-256 prefixes `cb13bcfe`, `3efb321e`, `930039db`). A separate
copied package installed as a path dependency and imported the public API;
both representations passed zero-weight-path and odd-cycle checks (consumer
log SHA-256 prefix `d7b39a63`). No Windows Dart run is claimed.

## Global and selection checks

The full-tree compiled doc-shard check, CI-S20 policy, 44 shard-policy unit
tests, source-input boundary, and corpus validation passed on the migration
tree. The same doc-shard/CI-S20/boundary/corpus checks passed on the feature
tree after regenerating the ignored local monolith (rendered SHA-256
`900082e582b900dbfd5833009a1b5c2d72001ccc200f9a3d6eea77133d193ea4`).
The corpus validation reported 210 cases and 328 files. The package-local
`npm run build` of the TypeScript doc-shard dependency reported inherited
missing paint-instructions/paint-vm-svg dependencies; its emitted compiled
CLI was used on the exact changed source. The full-tree Python policy,
boundary, and corpus gates passed independently of that npm failure.

Validated normal feature-only plan against migration commit `31bd147c`
(JSON SHA-256 `17237073e2139a7c9df66125e1467bbc429f693ba3236f291c2490118f6c5c6c`)
selects three affected packages and zero of 33 special jobs. Validated
combined plan against `main@ab771c4b` (JSON SHA-256
`8c1be2f075ac4376ea220d57d0274e7363741ae9e6717e12dd47c612c7640b9e`)
selects 11 affected packages and only `human-language-corpus`. The migration
alone has that same combined selection. Optional Dart and other build-tool
port flags are false in each plan; no redundant optional port is attributed
to the graph query.

The feature temp commit `55521206a18a911008cc5545eeae5f68ab7c8366`
merges with the queued corpus fix `62a4ae10` in either order to the same tree
`96d8b52062d3d523e18dbb21f8a5c6ce48901904`. On that synthetic tree,
the focused corpus fix suite passed 6/6, CI-S20/boundary passed, and corpus
validation remained 210/328. This is an integration simulation, not the
published warehouse head. Current main `936ddd888a2e6b9f20e2385c1640524220f6ad29`
has no scoped Dart graph, doc-shard registry, baseline, gate-script, or spec
overlap with the feature base and merges cleanly with the feature temp commit
to tree `73aea4e3522760797d9d747a175d6b320139e58f`.

The independent reviewer also proved clean pairwise merge trees against the
queued C#, Ruby, and Kotlin graph changelog registrations, with both entries
retained in each `DOC_SHARD_PLANS` result. Final staged-tree security review,
exact CI-S19 warehouse scan/preflight, remote verification, and queue posting
remain required. The designated parent is the sole queue-request poster.

## Refreshed release tree

Feature commit `6d6ac08ab91f9c4868ac693d0d602acf47944154` was merged with
`main@fe8cd587d8ae21adabeec1e3f4491a3fee0d76bf` as merge commit
`144a0fb71f049b03b2a0bae4249c411eba31f4e4` (tree
`4e9fe6b1ce313aed66976cee9992869f11c7b9ed`). The sole overlapping file
was the monolithic-baseline registry: main removed `rust/executor-protocol`
and this branch removed `dart/graph`; both deletions survive the clean merge.
The Dart source, tests, rank shard, and doc-shard CLI registration retain the
independently reviewed blobs. This was checked against the actual staged
merge tree before its commit.

On the exact merged tree, the compiled doc-shard check, CI-S20 policy,
source-input boundary, and corpus validation passed. CI-S20 reported no new
violations (log SHA-256 prefix `ce502461`); corpus remained 210/328. The
validated normal plan against merged `main@fe8cd587` has JSON SHA-256
`1ea6a57c850ff26b2cc88a6a5174ccd906a3c5ae170591ab6a0eceed360657ec`,
11 affected packages, and only `human-language-corpus` among 33 special jobs.
Optional Dart and other build-tool ports remain false. Package BUILD/model
and installed-consumer evidence is source-bound to byte-identical Dart blobs;
it was not rerun for inherited Rust and TypeScript main changes. Exact-head
CI-S19/security/remote preflight and coordinator queue handoff remain pending.
