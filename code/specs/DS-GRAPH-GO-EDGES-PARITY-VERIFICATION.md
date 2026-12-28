# Go graph `Edges()` representation parity verification

**Status:** current-main local candidate based on `c18942ef804d9298d843eac0a46a6025b90a1e3d`; exact-source local checks passed; independent Luna review passed. No hosted CI or merge is claimed.

## Scope

`Graph.Edges()` returns weighted edges sorted by weight, then left endpoint,
then right endpoint. The list representation already canonicalizes each
undirected pair. The matrix representation previously returned endpoints in
node insertion order, so equivalent graphs could have different public output.
The matrix path now canonicalizes each emitted pair before the existing sort.
It does not mutate graph state.

`Graph.AddEdge` treats a weight of zero as the default weight `1`; this receipt
makes no claim that zero-weight edges are representable.

## Source and dependency

The original reviewed candidate was `6bfaaab683f3964d2d99601834732e6d1cf8fc65`.
Its four-path patch is restacked onto exact live main
`c18942ef804d9298d843eac0a46a6025b90a1e3d`, after #23930 and #23935
merged. The source/test patch applied without conflict. The backlog row was
reconciled with current main, retaining current-main history. This receipt
tracks fresh local verification of the restacked tree.

## Exact-source evidence

Source base is `c18942ef804d9298d843eac0a46a6025b90a1e3d`.
Restacked `graph.go` Git blob is `ed8a445b759b0e0bef1ceab7087cd97b85c29694`;
`graph_edges_parity_test.go` blob is `464bf00429f79a986deb1c7697500972e17c1394`.
The working tree remained unchanged through the following checks, using task-local
Go 1.26.1 (`linux/amd64`):

- `go vet ./...`, `go build ./...`, and `go test -race ./... -cover` passed;
  package statement coverage was 95.7%.
- Exact-output tests cover reverse/nonlexical insertion, equal and different
  weights, negative weights, a self-loop, repeat calls, and unchanged node and
  edge-weight state.
- An independent plain-slice model checks all 64 four-node simple graph subsets
  across three bounded nonzero weight states, both representations, and two
  insertion histories: 768 comparisons.
- All eight other package fuzz targets passed 300 executions each. The new
  `FuzzEdgesCanonicalParity` passed exactly 30,000 executions with byte inputs
  capped at 64 bytes and graphs capped at five nodes and ten possible simple
  edges. The fuzz seed corpus is checked into the test; failure inputs can be
  replayed by Go's fuzz corpus mechanism.
- An external Go module importing the public graph API passed an exact-output
  consumer test for both representations.
- Independent Luna review found no blocking issue on staged tree `84ba74559b3b63325f121e6c41058cd314e7ffa1`.
- The original candidate's negative control temporarily restored matrix
  insertion-order endpoints; the focused parity test failed as expected. This
  negative control was performed before the current-main restack.

The finite model and fuzz run check only bounded cases. A bounded SAT/SMT
encoding is feasible; no solver or global proof is claimed. The existing
legacy `AddEdge` path can store non-finite weights; its total-order comparator
contract is separate follow-up work, not covered by this finite parity check.
