# Elixir undirected graph bipartite query

Issue: #24446. Base: `main@a4bf613229d17f8040e8b6126cfe3910286f5a10`.
Source pins: `code/packages/elixir/graph/lib/graph/graph.ex@f9c340162e8bc0aae9e3eb1e7aaa284e14affd63`, public facade `lib/graph.ex@61fe4d7d4c2f5e9cda068ae46be85b1b7092465d`, existing tests `test/graph_test.exs@0acd41b056446a9ea25e4bc87f793a223ac147ee`, BUILD `7d4884c1c895e59095434325e34b9776d715a16a`, and `mix.exs@01d5a4801f6e779b62344ec371e3fda94dffbb80`.

## Contract

Add `is_bipartite?/1` to `CodingAdventures.Graph.Graph` and delegate it from the public `CodingAdventures.Graph` facade. The query accepts a valid immutable undirected weighted graph in either `:adjacency_list` or `:adjacency_matrix` representation and returns a boolean. It assigns one of two colors to every connected component. Empty and isolated graphs, zero-weight paths, and even cycles return true; a self-loop or odd cycle in any component returns false. Disconnected graphs are bipartite exactly when every component is. String node keys follow the graph's existing exact map-key identity and traversal API; no display-string ordering or label rewriting defines identity. The query must not mutate the graph or its property bags.

Use an iterative FIFO frontier (Erlang `:queue`) with a color map updated when a node is enqueued. Traverse `nodes/1` and `neighbors/2`; their existing sorted-accessor behavior defines the order, not the truth value. An error from `neighbors/2` for a node returned by `nodes/1` violates the graph invariant and must not be silently treated as an empty list. The list representation costs O(V + E + sum of neighbor sort costs) after obtaining nodes; the matrix representation costs O(V^2 + sum of neighbor sort costs) through public neighbors, with O(V) color/frontier storage. Claims exclude the cost of constructing test graphs and do not claim constant-time matrix access.

## Independent verification

1. A separate test model enumerates all undirected edge subsets, including loops, on up to four vertices and finds a satisfying color assignment by brute force over 2^V assignments. The model must not call or copy the production traversal. Test both graph representations with zero and positive weights, disconnected components, and exact string labels.
2. Seeded, replayable add/remove sequences maintain a separate canonical node/edge model. Compare each query result with the independent assignment oracle after every mutation; print seed, operation history, and step on failure. Feed a fabricated wrong result through the same acceptance predicate and show rejection. Check original graph snapshots before and after queries.
3. Exercise a deep adjacency-list path whose node count and edge depth are explicit, plus an added odd edge, without a recursive query stack. Exercise public facade use in a clean consumer of the built package. Run the package's `mix deps.get && mix test --cover` with a pinned, task-owned Elixir/OTP toolchain and inspect coverage for the new branch rather than claiming the package percentage alone proves it.

## Documentation and release gates

The package has no README or changelog today. Add a package README, a new `CHANGELOG.d/_meta.md`, and one correctly ranked heading-digest shard under rule 12. Register the new changelog in `DOC_SHARD_PLANS` so the compiled `--check` gate validates it, then prove the exact compiled render, shard shape, and rank. Insert the registry entry away from queued edits and independently prove clean peer merges retaining both entries. Do not introduce a monolithic `CHANGELOG.md`. Audit rank against main, open PRs, and relevant warehouse refs. Keep the registry-self global cost separate from the graph-only normal plan.

Run full-tree doc-shard/CI-S20, source-boundary, corpus, selected package and validated normal plans. Inspect optional build-tool port flags and distinguish functional closure from false selection before claiming CI efficiency. Check a current-main and P0 corpus-fix integration tree, exact staged source/security review, CI-S19 history scan, private/trigger/open-PR guards, a fresh remote fetch, and exact-head preflight before a single `queue-request v1`. The parent agent is the sole queue comment poster. Queue after real prerequisites with truthful `after:` branches and keep hosted CI pending until observed. No SAT proof is claimed unless an independent solver is run; finite enumeration is model evidence, not SAT.

## Executed local verification

Source commit `24ccece201` has reviewed feature tree
`576b99bdbd9d5822b1a96485381817e9da20938c`; the package query, facade,
test, README, rank00010 changelog and DOC_SHARD_PLANS registration are scoped
to eight paths. The rank heading digest is `6cfb5b47`; the new package had no
monolith and the local rendered projection is ignored. Independent review
confirmed no rank conflict and clean pairwise registry merges with queued C#,
Ruby, Kotlin, C, Dart and OCaml heads. The graph query colors every component
with an iterative queue and preserves immutable graph values.

Task-owned, archive-verified OTP 27.3.4 and Elixir/Mix 1.18.4 ran the full
package `mix deps.get && mix test --cover`: 11 tests, 0 failures, 86.21% total
coverage and 85.61% on the Graph module (log SHA-256
`f8f17a57512b98214df19d99da5243c9d3898c446223558fa920f56291040825`).
A copied standalone Mix path-dependency consumer exercised the public facade:
1 test, 0 failures (log SHA-256
`617b4fd044e8453512c13cb66c12fa9db43ce1a7c22d07e39c05e65432155286`).
The test's independent satisfying-color assignment model covers all 1,099
undirected edge subsets with loops through four vertices in both graph
representations, plus 32 seeded 32-step add/remove replays per representation,
a fabricated wrong-result rejection through the same predicate, observable
read-only snapshots and an 8,192-edge depth case. Task-owned Z3 additionally
cross-checked only the finite model's coloring correspondence for those
1,099 subsets (log SHA-256
`af1aaea80126f6342365f6d0ea44df2872a1506dfdd208ed41936166809a8da6`);
the solver did not execute the Elixir query or prove arbitrary graph sizes.

The first feature-only registered changelog tree exposed four required
doc-shard guard failures, filed as P0 #24451. Its reviewed prerequisite is
`warehouse/doc-shard-registration-guards-main-9119@8172615f3524ab6fd6720be6f6ac81aa666c73a5`.
On current `main@84a090452911de0181f69076252d0c4aeee325c2`, guard, corpus
fix `warehouse/corpus-comment-only-main@62a4ae10`, and this feature merge
cleanly in both orders to tree `5884fad8c9bb4447c3b3035cb46e9ae7ff178adc`.
The Elixir package subtree, DOC_SHARD_PLANS entry, guard test and Books
workflow blobs retain their separately reviewed identities. Complete
doc-shard Vitest passes 1,041/1,041 (log SHA-256
`5ebc949d2ecec58f7475e25aa886c3f37dbb6707c278859a2ffc97e2b3620ea3`),
the focused P0 corpus consumer suite passes 6/6 (log SHA-256
`493e45dc57fbd70dc6c8a8ec7b60c71a42abf5d8e95b6b46e519adad10695853`),
and compiled doc-shard global `--check`, CI-S20 with no new violations
(log SHA-256 `07897e4e2cd1dbb42f28fc029b52e060dc999772d4c34ab06b26568c6ec5ec4f`),
sync-boundary and corpus validation 210/328 pass. The ancestor-valid feature
plan after guard and corpus (JSON SHA-256
`e32b390544907857e0b03b6f60aee936c5c88029ea5dde98018a88e1cfe2b899`)
has nine affected packages, only human-language-corpus among 33 special
flags, force false and all optional build-tool ports false. These are local
integration results; at that stage hosted CI, the current-main release head
and CI-S19 remote preflight were pending. Queue after the guard and corpus
branches.

## Current-main release addendum

Receipt commit `930426908b` merged with
`main@84a090452911de0181f69076252d0c4aeee325c2` as `9fb0962397`;
the conflict-free tree `bad4515c9f5c0574edb1bdaea4bedeeb3974db6f`
matches the independently reviewed merge-tree. Inherited release workflow,
Rust EDSAC and matrix paths account for the staged drift; no Elixir graph,
doc-shard registry or receipt path overlapped. The reviewed source, tests,
changelog and registry blobs are unchanged. On the exact merged tree, compiled
doc-shard global `--check`, CI-S20 with no new violations (log SHA-256
`07897e4e2cd1dbb42f28fc029b52e060dc999772d4c34ab06b26568c6ec5ec4f`),
sync-boundary and corpus 210/328 passed. Its validated normal plan against
the merged main parent (JSON SHA-256
`f2d70ec3f55d2386da467b9a5ffc8cd2d6229ccb752abdc0fe0ca0fd8235d961`)
has nine affected packages, only human-language-corpus among 33 specials,
force false and all optional build-tool ports false. Source-bound Mix/model
and guard+corpus integration tests remain valid by exact blob identity.
Hosted CI and exact remote CI-S19 preflight remain pending.

## Current-main additive registry restack

The queued feature head `12c1154a02c09404e7b5effbb4640c611455458c`
was restacked on `main@c1929fc4d83ce06c3659d2fad00028ac75413497`.
The only merge conflict was the additive `DOC_SHARD_PLANS` hunk: current main
added Go storage-lsm-run-intent-journal beside this feature's Elixir graph
plan. The resolution retains both entries and main's separate Rust NIB plan.
The Elixir graph implementation blob remains
`b4b6a0c717403efc5babf7d2adc61f921bfd053e`, the bipartite test blob
remains `03655a0aad685a79d2b9120484ca5fed47937d9e`, and the resolved
doc-shard registry blob is `e5a8776340badc16c6fb45f7bb896ca3ae98ebe3`.
The main merge commit is `cc0911cee1d97cf4bf51b649dd6b7680d51129b8`.

Task-owned OTP 27.3.4 archive SHA-256
`dfdcfc20c36dd049ae89f77d55c36a5b0630018f09c7142c073c366a5cf55e66`
and the upstream SHA-256-verified Elixir/Mix 1.18.4 OTP-27 archive were
used for exact-source `mix deps.get && mix test --cover`: 11 tests, zero
failures, 86.21% total coverage (85.61% Graph.Graph). A separate copied Mix
path-dependency consumer exercised the public facade in both representations:
one test, zero failures. The prior finite model and solver bounds remain tied
to byte-identical graph source and tests; no new arbitrary-size proof is
claimed.

Guard prerequisite `warehouse/doc-shard-registration-guards-main-9119` is
now at `53f177dba2dc1fc218a9d026e90419acde125116`; corpus prerequisite
`warehouse/corpus-comment-only-main` is at
`62a4ae10442c7fea45c9475d327f90254108954f`. Both integrate cleanly
with the restacked feature. Feature-first synthetic commit `5621d4aab7fb` and
guard/corpus-first synthetic commit `459066bd0816` have the same tree
`1b92e691fe9bbaab0a10ea112cd1bf1fd370270b`. On that exact combined
tree, compiled global doc-shard `--check` passes, full doc-shard Vitest passes
1,052/1,052, CI-S20 finds no new violations (693 shard directories, 55
baselined repeated ranks, 5,745 baselined monoliths), the 44 CI-S20 units
and five graph-guard real-index controls pass, sync-boundary is in sync,
corpus validates 210 cases/328 files, and six focused corpus consumer tests
pass. CI-S20 also passed on the feature-only current-main tree.

The feature-only normal Go plan against current main discovers 6,546
packages, selects nine affected with `force=false`, and selects only
`human-language-corpus` among special jobs (JSON SHA-256
`b23dcd8168227ad05f5d06f32fda4aa14a4f22f310843e587ebeff93f75f15a4`).
The ancestor-valid combined-tree plan against synthetic guard-plus-corpus
base `16c25d1bd404a9295b3b25aae26de5d70d802f26` has the same bounded
selection (JSON SHA-256
`9a91f209ea2d89ff2313d72e4bef37cf5bb702f03c71f1f62646aebd2ea8f0c1`).
All optional build-tool port jobs are false in both plans. The feature-first
plan against current main also includes prerequisite changes and is not the
release-selection evidence. These are local Linux and synthetic integration
results; native Windows, hosted CI, and coordinator admission remain pending.
