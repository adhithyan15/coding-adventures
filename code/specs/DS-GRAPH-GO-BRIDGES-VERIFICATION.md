# Go graph bridges verification

## Scope and representation facts

`Bridges` returns the cut edges of an undirected `go/graph` `Graph`. It uses a
Tarjan discovery-time/low-link traversal over the public neighbor and weight
queries, returns canonical endpoints, and sorts by `(Left, Right)`. The stored
edge weight is preserved. The low-link traversal is `O(V+E)`; package sorting
of nodes/neighbors and the output adds deterministic-ordering costs. Both
adjacency-list and adjacency-matrix
representations are supported.

The package is a simple graph: `AddEdge` overwrites the weight for an existing
unordered endpoint pair. Neither representation can preserve parallel edges,
so this API has no multiplicity semantics. Self-loops are representable but
never bridges. Disconnected components and isolated nodes are included in the
definition: removing an edge is a bridge exactly when the component count
increases.

## Verification plan and evidence

- Unit cases cover a cycle, a path tail, disconnected components, an isolate,
  a self-loop, stored weights, canonical endpoint order, and both
  representations.
- Independent deletion oracle: it stores only a five-vertex Boolean edge
  table, counts components by BFS, removes each candidate edge, and compares
  the count. It does not use `Graph` traversal or edge query helpers to derive
  the expected answer.
- Exhaustive domain: all `2^10 = 1,024` labeled simple graphs on five nodes,
  on both graph representations.
- Negative control: a deliberately incomplete answer for a two-edge path
  must be rejected by the oracle.
- Native fuzz encoding: `byte[0] % 6` selects zero to five vertices; bytes 1
  and 2 form a little-endian edge mask in the fixed ten-slot K5 order. Extra
  bytes are ignored, short inputs are zero-padded. Failures print the original
  bytes in hexadecimal; seed inputs are committed with the fuzz target. The
  BUILD campaign is count-bounded at 30,000 executions.
- SAT: an exact SAT encoding could assert component reachability before and
  after edge deletion, but it adds little over exhaustive enumeration of all
  K5 graphs and all candidate edges. No SAT solver or proof is used, and no
  arbitrary-size correctness proof is claimed.

## Local run receipt

At the sparse clone of live main `e75046b7c5bcb1495150580b219af3fc37c83d26`,
Go 1.26.1 ran `go vet ./...`, `go build ./...`, and `go test -race ./... -v
-cover` successfully. The race test reported 95.3% statement coverage. The
native command `go test -run=^$ -fuzz=FuzzBridgesDeletionOracle
-fuzztime=30000x -parallel=1 .` passed all 30,000 executions. A fresh module
with the package copied under a local `replace` directive compiled and ran a
consumer that called `Bridges`, printing `[{A B 3} {B C 4}]` for a two-edge
path. No source checkout, refs, or object store in the workspace checkout were
modified; Go caches and temporary consumer are under `/dev/shm`.

The bounded exhaustive domain establishes parity for all simple graphs through
K5 only; the Tarjan argument and code review cover larger inputs without formal
proof. Independent review is pending.
