# Go checked concurrent graph constructor verification

## Source and contract

This additive item restacks only the reviewed concurrent-constructor delta
from `warehouse/go-concurrent-repr-checked@5a1729f8aedaa996a4afd0d481169ecf1bcd8a2a`
on final durable, security-amended ordinary checked repr
`warehouse/go-graph-repr-latest-main@5e28bd10781a68e862c79e6767ed4a2b74ca5af6`.
Main was `d38f7bc7bf68b6f68958d6b90a8d6804d52ff0a8` at selection;
`76d42f0b53e775d20680b85619aabc2d3f9aebf8..d38f7bc7bf68b6f68958d6b90a8d6804d52ff0a8`
has no changes in this item's graph package, contract, backlog or receipt
paths. The later `d38f7bc7bf68b6f68958d6b90a8d6804d52ff0a8..012c54a2c2412dd64c18f66b22d8f7bfa664118d`
advance is also disjoint from those paths. The parent graph algorithms and
edge-order source remain unchanged.
`NewConcurrentGraphChecked(repr)` calls `NewChecked(repr)` once and wraps its
successful graph in the existing synchronized owner. It accepts `""` as
adjacency list, plus `AdjacencyList` and `AdjacencyMatrix`; every other string
returns nil and the fixed `ErrInvalidGraphRepr` sentinel without echoing
arbitrary input. No independent
validation policy or second Graph allocation is introduced. The old
`NewConcurrentGraph` keeps its empty-list and unknown-string matrix fallback
and original unknown `Repr()` value.

## Bounded verification

- The existing representation table now checks both checked constructors and
  both legacy constructors on the empty alias, two constants, an ASCII typo
  and a Unicode unknown value. It checks `errors.Is`, nil on invalid input,
  representation/storage behavior, and edge operations.
- A 65,536-byte control-heavy invalid repr asserts that both checked
  constructors return nil and the same fixed error identity, bounding the
  wrapper error size independently of caller input length.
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
  snapshots, then checks two rejected classes, the long control-heavy input
  and legacy fallback under `go run -race`.

SAT solving does not add useful evidence for this finite constructor input
contract. No unbounded proof, hosted CI or registry publication is claimed.

## Local gates

Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. Focused
race-enabled constructor and parallel-operation tests passed. The exact full
package `BUILD` passed vet, build, race-enabled tests at 96.5% statement
coverage, and all native fuzz lanes. The updated representation target ran
at least 3,000 replayable executions against the 3,000-execution BUILD
budget. Existing package graph-model/fuzz suites are regression gates, not
new proof of this constructor. The external module consumer passed with
`go run -race`.
Independent correctness and CI-S19 security review passed for the staged
source and verification evidence; the finishing commit identifies the final
reviewed tree.
