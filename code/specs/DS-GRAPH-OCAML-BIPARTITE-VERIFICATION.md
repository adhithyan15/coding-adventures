# OCaml graph bipartite verification

Issue: #24427. Base: `main@fe8cd587d8ae21adabeec1e3f4491a3fee0d76bf`.
Source pins: `code/packages/ocaml/graph/src/coding_adventures_graph.mli@bb7296ef981f0e38c0ce9181744e319ac23c5aa6`,
`src/coding_adventures_graph.ml@52891fa4f9193ba932420ae360a8dff77b52d1c2`,
`test/test_graph.ml@71339e2668d5e50fdcd016ded2f2724654433938`,
`BUILD@fd7670631935f2318fa6d8acb3817dbb29fe1054`, and
`CHANGELOG.md@3f390bb85ab676990fb7272c0cb0af64fea4cd25`.

## Contract

Add `val is_bipartite : t -> bool` to `Make (Node : Map.OrderedType)`.
Iteratively two-color every connected component, using `Node.compare`
through the functor's ordered map/set identity. The query must not mutate
the graph or reinterpret a zero-weight edge as absent. Empty, isolated,
zero-weight paths, and even cycles return `true`; self-loops and odd cycles
return `false`, including when they lie in a disconnected component. Both
adjacency-list and adjacency-matrix representations return the same answer.
Do not swallow an internal neighbor lookup failure for a node returned by
the graph itself. Extra color/queue space is O(V); ordered-map work adds
comparison costs, and matrix neighbor enumeration can be O(V²).

## Verification boundaries

1. Independently enumerate every undirected edge subset, including loops,
   for up to four vertices. An oracle enumerates all two-color assignments
   over a separate model edge set; it must not call the production traversal.
   Run both representations and compare through one acceptance predicate.
2. Run a deterministic seeded add/remove history with model edges held
   separately; report seed, history, and step on failure. Feed a fabricated
   wrong Boolean through the same acceptance predicate and prove rejection.
   Exercise empty, disconnected, zero-weight, self-loop, even/odd cycles,
   read-only before/after graph snapshots, and a deep acyclic path. A deep
   run bounds evidence to the executed size and environment.
3. Use the package's pinned OCaml 5.2.1, dune 3.17.2, Alcotest 1.9.0,
   bisect_ppx 2.8.3, and ocamlformat 0.27.0 with task-owned opam/toolchain
   state where feasible. Run official BUILD and a copied-package opam/dune
   consumer importing the public functor. Record any missing toolchain or
   platform limit rather than claiming unexecuted tests. Finite color
   assignment is SAT-feasible; claim no solver proof unless one is run.
4. Before feature source, migrate the monolithic changelog byte-exactly
   in a separate reviewed commit. Register the OCaml graph path in
   `DOC_SHARD_PLANS`, remove only its stale CI-S20 monolithic baseline row
   after validation, ignore the local rendered monolith, and audit a free
   ranked shard plus queued C#/Ruby/Kotlin/C/Dart registry merge overlap.
5. Run exact full-tree compiled doc-shard, CI-S20 policy and unit,
   source-input boundary, corpus, and validated feature-only/combined normal
   plans. Inspect optional build-tool port selections. Require independent
   exact-tree/security review and CI-S19 scan/private/trigger/open-PR and
   exact-head preflight before warehouse handoff. The designated parent is
   the sole `queue-request v1` poster; verify the returned comment bytes
   and one active request for the branch/head.

## Local verification receipt

At the reviewed feature tree (temporary commit `149baf59dbff31cb238739cbb4d175d62cffa528`
on migration `c1dc445a117b78cfa8d25dd81739d6d4a75f115f`), the source and model
tests passed under a task-owned OCaml 5.2.1 switch with dune 3.17.2,
Alcotest 1.9.0, bisect_ppx 2.8.3, and ocamlformat 0.27.0. The official
`dune build @fmt` and instrumented `dune runtest --force` passed all seven
existing and six new test cases. The new tests enumerate every undirected
edge subset, including loops, through four vertices against a separate
two-color assignment oracle, run 64 seeded histories of 32 mutations,
reject a fabricated wrong result through the same predicate, and check a
10,000-edge path and read-only snapshots. Bisect reported 388/399 source
points (97.24%) for the whole graph module. This is finite evidence, not a
proof for arbitrary graphs. No SAT solver was run.

The official opam 2.5.2 binary signature was verified with the task-owned
keyring (signer fingerprint `92C5 26AE 50DF 3947 0EB2 911B ED4C F1CA 67CB AA92`).
A copied provider was installed from a separate directory into the task
switch; an external Dune executable imported the public functor and passed
zero-weight path and odd-cycle assertions for both representations (consumer
log SHA-256 `98d91ec26deb95b9849da16e8b5283eb7e9fe4af1cfdfe31f1828afaf5d8a8b1`).
The Windows BUILD was not executed on this Linux host.

The separate migration reproduced the original changelog byte for byte
(SHA-256 `e87b1427f1840c1b7508e3b7d6d33fff0dfc62b17b316bd5751041d0f090d736`).
The full feature checkout passed compiled doc-shard `--check`, CI-S20 with
no new violations, 44 policy unit tests, source-input boundary sync, and
corpus validation of 210 cases/328 files. The sibling TypeScript package's
full npm build remains blocked by an inherited local paint-vm dependency
error; its same-source compiled CLI completed the document gates. Generated
`_meta.md` has one reviewed blank-EOF diff warning required by byte identity.

Validated normal plans on that tree selected four affected packages for the
feature-only diff (JSON SHA-256 `efc86a05854c87f9afb75bbd579f778174699da75af1449dbae0dddc45176f4c`)
and 12 for migration plus feature (JSON SHA-256
`8a1032a0a5d8ef2f18797a8a2fc895c69951757f06373a84100cd8696d676fa7`).
Both select the direct OCaml capability gate and the shared Python
`contracts-build-tool-conformance` step; only the combined plan also selects
human-language corpus. The contract step's graph-only selection is tracked
separately in #24435 as a CI-efficiency issue. It is not an OCaml build-tool
port compilation. Optional Java, Kotlin, Dart, and other build-tool port
jobs are false in both plans.

The feature and queued corpus fix `62a4ae10` merge conflict-free in both
orders to the same tree `6a433ecf82c2d97603cb2d66037064ec11f17906`;
reviewed OCaml source/test/shard blobs survive unchanged. Local focused
corpus-fix regression passed all six tests on the merged tree (82.249 s,
log SHA-256 `83402e84a3633a559acb3c869cd78ce5bbaaa86eeea4230edacaffb8deab0f72`),
and the separate corpus validator again passed 210 cases/328 files.
Fresh main `71ba903ce685527d7b3f8a399dbe7e423e440eea` has no scoped OCaml,
doc-shard, gate, registry, or receipt path overlap, and merges cleanly with
the feature tree to `35b5a0a062ec241cfd68ae7788d91f9fa37c1687`.
At that stage, current-main release checks, hosted CI, exact remote
preflight, and queue admission remained pending.

### Current-main release addendum

The reviewed feature commit is `8557d8627813fb98897e7e031435228ffee9cf59`
(tree `6df6406f2ba34ab9283d740dafc50f5a1d87c723`). The independently
reviewed merge commit `84c8eb2479fbe804cafe911a47a278779ad2510a`
has parents feature and main `71ba903ce685527d7b3f8a399dbe7e423e440eea`,
tree `7dece451c6f447e6fab1ae1e2eaa0e3930d4c1f0`. Its six inherited
Rust EDSAC/VER31F paths have no OCaml graph, registry, or receipt overlap;
the feature source/test/shard blobs are unchanged.

On that exact merged tree, compiled doc-shard `--check`, CI-S20 with no new
violations, source-input boundary sync, and corpus validation of 210/328
passed. The validated normal plan versus main selected 12 affected packages
(JSON SHA-256 `af1174cf033835d8025f3c9eec56acb4ee05892c64a9575f2d48fd4fd615b34c`):
OCaml capability, human-language corpus, and the shared Python contracts
step are the only selected special jobs. Optional build-tool ports remain
false. The package BUILD and copied consumer results above remain tied to
identical source blobs. This is local evidence; hosted CI and remote
preflight are pending.
