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
