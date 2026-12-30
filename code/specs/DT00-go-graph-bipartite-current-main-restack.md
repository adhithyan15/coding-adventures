# DT00 Go graph bipartite current-main restack

## Lineage and scope

Restack the independently reviewed `warehouse/go-graph-bipartite` at
`62313a626955371fd0476a84fc7cded172316763` (old base
`969cd48a1786e23c11904a2aad0aa9ddf97eea3c`) onto
`main@8c166f97d2101c97baced703af671b4c0aac1347`. At this main,
`graph.go` is blob `072f5f7f02636c1566eed3cbc567343cb478dad0`,
`algorithms.go` is `932f8c4f61dd69cb52fe8a2a36aa905881787421`, and both
BUILD recipes are `4d9f9b33bf4ee66eed6fd96ed9bdd9b403aedab8`:
the same inputs as the old feature base. Transplant the reviewed package
feature and its DT00 contract/verification spec without overwriting current
Graph storage or unrelated main changes. Preserve byte-identical old feature
blobs when they remain valid; review any difference independently.

The old branch and current main both edit `data-structures-backlog.md`.
Reconcile the current-main DS row in a separate reviewed metadata commit;
do not replay the old backlog blob. Before queue handoff, verify that the
resulting head merge-trees cleanly with queued prerequisites.

Main already has `code/packages/go/graph/CHANGELOG.d/_meta.md` and
`bridges.md`. Add the old bipartite entry to this existing shard directory.
Do not replace the tracked monolithic changelog or migrate historical text
as part of this restack. Run the repository-wide CI-S20 policy check on the
complete tree; the directory is not a declared doc-shard rebuild plan.

## Predicate contract

`IsBipartite(*Graph) bool` checks every component of the concrete undirected
Graph with an iterative two-color traversal. Empty graphs and isolates pass;
self-loops and odd cycles fail. A zero-weight edge is still an edge, and no
weight or property affects the Boolean result. The function does not mutate
the Graph. Both adjacency representations and insertion orders must agree.
Go's sorted node and neighbor reads give list time
`O((V+E) log(V+1))`, matrix time `O(V²+E log(V+1))`, and `O(V)` auxiliary
color/queue storage, assuming bounded string-comparison cost.

## Renewed evidence and release boundary

Run the original independent assignment model for all 32,768 loop-inclusive
five-node topologies in both representations; replay the seeded mutation
histories and bounded native byte fuzz. Execute a fabricated negative through
the same acceptance predicate. Exercise an external Go module consumer and
the package's build, vet, race, coverage, and official BUILD recipes on the
complete restacked tree. Run global doc-shard/CI-S20, boundary and both corpus
gates; report inherited exact-stack corpus failure separately from a disposable
integration with the reviewed P0 corpus fix. Use normal validated feature and
combined package plans, with exact selectors, counts and orphan status.

Finite two-color enumeration is an independent oracle for the bounded domain;
it is not an unbounded proof or a SAT-solver run. Local Linux checks are not
native Windows or hosted CI. Require an exact staged-tree independent review,
CI-S19/security review, warehouse remote verification and read-only preflight
before a formal queue request. Queue publication and any PR are coordinator
actions after the reviewed corpus prerequisite; neither is established here.
