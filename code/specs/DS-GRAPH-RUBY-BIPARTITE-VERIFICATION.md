# Ruby undirected graph bipartite query

Issue: [#24388](https://github.com/adhithyan15/coding-adventures/issues/24388).
Source base: `main@3e83473368123f7c2e86533fa7cc532a655fe92d`; `code/packages/ruby/graph/lib/coding_adventures/graph/graph.rb` blob `7766be6979cace6a627099b2baa9850cfc96f2fd`, `test/test_algorithms.rb` blob `5c08d4c9fe4c7075301fe505a93a9fb8a5b2e5c9`, `BUILD` and `BUILD_windows` blob `bfdecda6082fa332f8c553b79f8bf29b89f4a58c`.

## Contract

Add `CodingAdventures::Graph.is_bipartite(graph)` as a read-only query over the undirected `Graph` API, for both `GraphRepr::ADJACENCY_LIST` and `GraphRepr::ADJACENCY_MATRIX`. It returns a boolean and does not expose colors. Traverse every component iteratively with two colors. An empty graph, isolated nodes, disconnected union of bipartite components, and even cycles return `true`; self-loops and odd cycles return `false`. Edge presence is independent of weight, so a zero-weight edge still constrains coloring. No recursion or input mutation. A repeated read before and after a query yields the same nodes, edges, and weights.

Use Graph's existing node membership and neighbor APIs. Coloring and visit identity must use Ruby `Hash`/`Set` key semantics (`hash`/`eql?`), as graph adjacency storage does; `inspect` is display/order only and must not distinguish nodes in the algorithm. Include distinct custom label objects with deliberately equal `inspect` strings and distinct hash/equality values. Do not change Graph's existing sorting or other algorithm contracts in this item.

## Delivery order and checks

1. Migrate `code/packages/ruby/graph/CHANGELOG.md` (base blob `84f82f7544860fe36e33c3781b1108bdcb8a2f92`) into ranked `CHANGELOG.d/` shards in a separate reviewed commit. The compiled document-shard CLI must render exactly the original monolith bytes; audit rank collisions across main and relevant warehouse refs. Add the feature shard only after migration.
2. Add focused tests for all contract cases and both representations. The independent oracle enumerates all 2-color assignments for every simple graph up to a bounded small node count and tests edge constraints without calling the implementation. Seeded replay histories include add/remove node and edge, self-loop, zero weight, disconnected components, and repeated reads; record seed and bound. Send a fabricated always-true result through the same acceptance predicate used for positive histories and require rejection. Add a long path/cycle to exercise iterative depth safety.
3. Run Ruby package `BUILD` and inspect identical `BUILD_windows` bytes; run a clean external consumer against the built gem, not the source checkout. Run global compiled doc-shard, CI-S20, boundary, corpus and normal validated Go build plans on the exact source tree. Distinguish feature-only selection from migration and combined prerequisite plans. Verify copied/installed artifact and log hashes.
4. Assess SAT only as a bounded feasibility note: finite small-graph coloring can be exhaustively checked, but no general SAT proof or unbounded correctness claim is made. Independently review the exact staged tree, CI-S19 security/preflight and remote blobs/trailers before queueing. The release queue poster is the parent coordinator only, after an explicit single-poster handoff; recheck branch/head comments before any retry.

Record package, model, replay, mutant, artifact, global and plan commands/hashes and any limits in a bounded receipt. Avoid a shared backlog Markdown row under `CLAUDE.md` rule 9.
