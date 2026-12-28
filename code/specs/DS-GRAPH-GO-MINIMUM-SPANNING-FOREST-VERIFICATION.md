# Go minimum spanning forest verification

## Delivery status

The current-main restack is the local merge commit
`efb504cf50c7c77bea3ecab5155e34bc28d958bb` (tree
`e3f7d81364dcc2619beeb73c90c4aa8356a7a96e`). Its first parent is the prior
MSF PR head `1f4779b4c02fa45103dd3b7aee65089f06e56992`; its second parent is
current main `6b6203e1d578881d50059bdc34cea3c3a6e306ea`, which includes the
Go Bridges merge. The restack retains both graph algorithms, their source
contracts, and verification receipts.

PR #23935 remains open at its old remote head
`1f4779b4c02fa45103dd3b7aee65089f06e56992` until this candidate is pushed.
GitHub currently reports that old head as conflicting with main; its squash
auto-merge request remains enabled. At the last hosted check snapshot, 11 jobs
had succeeded and one was queued. Hosted CI has not yet run for this local
restack candidate. Local gates below passed on the merged source tree.

## API and contract

`MinimumSpanningForest` is additive. It returns selected edges, all connected
components including isolated nodes, and total weight. Empty and disconnected
graphs are valid. Finite negative weights are accepted; self-loops are ignored;
stored NaN and infinite weights are rejected. Existing connected-only
`MinimumSpanningTree` behavior is unchanged.

For deterministic selection across representations, MSF canonicalizes endpoint
orientation on its own copy of `Graph.Edges()` and sorts by weight, left label,
then right label. `Graph.Edges()` itself still has a separate representation
orientation difference for matrix graphs whose node insertion order differs;
this MSF-specific work does not change or claim to fix general `Edges()` parity.

The total is accumulated in selected-edge order using `float64`. The function
returns `ErrForestWeightOverflow` if any intermediate sum is non-finite, even
when a later mathematical cancellation might return the total to range. It
checks before adding the edge to the returned forest.

## Verification evidence

The merged graph package passed the following local checks with Go
`1.26.1 linux/amd64` (the module declares Go 1.23). Caches and temporary files
were task-owned under `/dev/shm`.

- `go test ./...`: pass.
- `go test -race ./... -cover`: pass; 95.6% statement coverage.
- `go vet ./...`: pass.
- `go build ./...`: pass.
- `go test -run=^$ -fuzz=FuzzMinimumSpanningForest -fuzztime=300x -parallel=1 .`: pass.
- `go test -run=^$ -fuzz=FuzzBridgesDeletionOracle -fuzztime=30000x -parallel=1 .`: pass.
- Exhaustive four-node oracle: all 729 absent/negative/positive edge states,
  each checked against both adjacency-list and adjacency-matrix graphs.
- Seeded K4 mutations: 120 replayable states from seed `0x4d5346`, each checked
  in both representations against independent subset enumeration.
- Overflow tests cover positive overflow and a negative overflowing intermediate
  followed by a finite cancellation edge. The valid-but-heavier forest control
  confirms the independent oracle distinguishes a suboptimal candidate.

The local checks above cover the merged MSF and Bridges source. They do not
replace hosted CI on the pushed PR head.

## SAT feasibility and limits

The bounded independent subset oracle is exact for its 729 four-node graph
states. No SAT/SMT claim is made. A SAT encoding could check a fixed finite graph
with a bounded edge-selection model, but it would not cover arbitrary graph
sizes or IEEE-754 accumulation/cancellation semantics without extra assumptions.
The exhaustive oracle plus independent seeded and byte-fuzz checks provide the
current bounded evidence.

## Environment and follow-up

The isolated restack and task-owned Go toolchain/cache were kept under
`/dev/shm/pr23935-msf-restack`; the shared source checkout was not modified.
At the last check, 3.5 GiB remained free in `/dev/shm`, above the 250 MiB floor.

Backlog follow-up: investigate the existing general `Graph.Edges()` endpoint
orientation difference between adjacency-list and adjacency-matrix
representations. MSF canonicalizes a private edge slice and does not mutate the
graph or alter connected-only MST behavior.
