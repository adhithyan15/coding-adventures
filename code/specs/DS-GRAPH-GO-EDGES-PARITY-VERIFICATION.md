# Go graph `Edges()` representation parity verification

**Status:** local candidate only; publication depends on PR #23935 being
published, followed by a fresh restack and verification. This receipt does not
claim a merge, hosted checks, or package publication.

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

The candidate was created in an isolated `/dev/shm` clone at live-main snapshot
`274dc0ed30615b31b807bce65355cc7397d58ea5`. On the later recheck, live main
was `e979633bcfac25a144320c77e328036abae2994c`; the commits between that
snapshot and this observed head changed files outside this patch. The candidate
has not been restacked onto that later head. PR #23935 remains open in the
observed state and already identifies this public `Graph.Edges()` orientation
issue as a separate follow-up. This work must be restacked and rerun after
#23935 is published.

## Evidence

- Go 1.26.1: `go vet ./...`, `go build ./...`, and `go test -race ./... -cover`
  passed; package statement coverage was 95.0%.
- Exact-output tests cover reverse/nonlexical node insertion, equal and
  different weights, negative weights, a self-loop, stable endpoint ordering,
  repeat-call behavior, and unchanged stored edge weights.
- An independent plain slice model checked all 64 four-node
  simple graph subsets across three bounded nonzero weight states, both graph
  representations, and forward/reversed insertion histories: 768 comparisons.
- `FuzzEdgesCanonicalParity` passed 30,000 executions with byte inputs capped
  at 64 bytes and graphs capped at five nodes and ten possible simple edges.
- A negative control temporarily restored matrix insertion-order endpoints;
  the focused parity test failed on both insertion histories as expected.
- A separate module importing the public package API passed an exact-output
  `Graph.Edges()` consumer test.
- Independent Luna review found no blocking issue. Its suggested stronger
  no-mutation assertion was added and the focused package tests passed again.

The finite model and fuzz run check the stated bounded cases; they are not a
general proof. A bounded SAT/SMT encoding of endpoint normalization, ordering,
and representation parity is feasible, but no solver was run and no SAT/SMT or
global-proof result is claimed.
