# Go checked concurrent graph constructor verification

## Source and contract

This additive item is stacked on reviewed durable
`warehouse/go-graph-repr-contract-audit@3121f284aca2a96f8a62a7735fc192b7d2549581`.
Main was `466d81d8cd033a57afad711bd3c98a837e942e37` at selection.
`NewConcurrentGraphChecked(repr)` calls `NewChecked(repr)` once and wraps its
successful graph in the existing synchronized owner. It accepts `""` as
adjacency list, plus `AdjacencyList` and `AdjacencyMatrix`; every other string
returns nil and an error wrapping `ErrInvalidGraphRepr`. No independent
validation policy or second Graph allocation is introduced. The old
`NewConcurrentGraph` keeps its empty-list and unknown-string matrix fallback
and original unknown `Repr()` value.

## Bounded verification

- The existing representation table now checks both checked constructors and
  both legacy constructors on the empty alias, two constants, an ASCII typo
  and a Unicode unknown value. It checks `errors.Is`, nil on invalid input,
  representation/storage behavior, and edge operations.
- A separate race-enabled test performs 32 parallel `AddEdge` calls for each
  accepted representation input. After those writes, the graph has 33 nodes
  and its detached snapshot has exactly 32 expected edges. A later live-graph
  edge makes 34 nodes without changing the earlier snapshot.
- The existing replayable `FuzzGraphReprConstructors` target now checks the
  concurrent checked and legacy constructors for byte-string representations
  of at most 32 bytes. It seeds empty, valid constants, ASCII unknown, NUL
  and Unicode; longer inputs return without an assertion. Its accepted-set
  predicate follows the finite API contract, so this is bounded robustness
  evidence rather than a general proof.
- A separate external Go module imports the public API using a local
  `replace`, checks all accepted classes with 16 parallel edge additions and
  snapshots, then checks two rejected classes and legacy fallback.

SAT solving does not add useful evidence for this finite constructor input
contract. No unbounded proof, hosted CI or registry publication is claimed.

## Local gates

Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. Focused
race-enabled constructor and parallel-operation tests passed. The exact full
package `BUILD` passed vet, build, race-enabled tests at 96.5% statement
coverage, and all native fuzz lanes. The updated representation target ran
3,009 replayable executions against the 3,000-execution BUILD budget. Existing
package graph-model/fuzz suites are regression gates, not new proof of this
constructor. The external module consumer passed with `go run -race`.
Independent exact-tree correctness and CI-S19 security review are recorded
by the finishing commit trailer after review.
