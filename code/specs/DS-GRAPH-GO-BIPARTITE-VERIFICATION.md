# Go graph bipartite verification

## Contract

`IsBipartite(*Graph) bool` tests whether every undirected edge can cross a
two-color partition. It visits every component with an iterative queue, without
mutating the graph. Empty graphs and isolated nodes pass. A self-loop or an
odd cycle in any component fails. Stored weights and properties do not affect
the result. The two graph representations have the same Boolean contract.

## Independent evidence

- Controls cover empty and isolated graphs, disconnected weighted paths with
  zero/default, negative, and non-finite weights, a triangle, and a self-loop
  for each representation. The oracle negative control rejects a triangle.
- An independent Boolean edge table is built for every one of the `2^15 =
  32,768` loop-inclusive topologies on five labeled nodes. Expected results
  enumerate all `2^5` color assignments directly from that table; they do not
  use `Graph.Neighbors`, the production traversal, or its color map. Each
  topology is checked in both representations: 65,536 result comparisons.
- A fixed `0xB1A7` PRNG seed drives 512 histories per representation, with
  6–12 nodes and 40 edge toggles per history. The independent assignment
  oracle is rerun at every step, then compared against both forward and
  reverse node/edge insertion: 81,920 result comparisons.
- Native Go fuzzing uses byte zero modulo nine for 0–8 nodes, then up to 36
  upper-triangle bytes including loops; the first byte after those slots
  selects insertion order. Missing bytes mean absent edges and later bytes
  are ignored. The byte string is
  printed in hex on failure for replay. Committed seed inputs cover empty,
  short, loop-like and nontrivial cases. The package BUILD runs 3,000
  executions of `FuzzIsBipartiteAssignmentModel`.
- A separate Go module uses a local `replace` directive to import the graph
  module and call `IsBipartite` on both representations, accepting a path and
  rejecting a triangle. This tests the public import surface, not publication.

The predicate could be encoded as a two-color SAT problem, but exhaustive
assignment enumeration is simpler and exact for the five-node domain. No SAT
solver or general-size formal proof is claimed. The seeded histories and fuzz
campaign sample larger states; they do not make the domain exhaustive.

## Local gate receipt

Base: live `origin/main` `969cd48a1786e23c11904a2aad0aa9ddf97eea3c`.
Toolchain: task-local official Go 1.26.1 for Linux amd64. The relevant
package source passed `go vet ./...`, `go build ./...`, and `go test -race
./... -cover` (96.0% statement coverage). The native bounded fuzz command
`go test -run=^$ -fuzz=FuzzIsBipartiteAssignmentModel -fuzztime=3000x
-parallel=1 .` passed 3,000 executions. The separate consumer printed
`adjacency_list passed` and `adjacency_matrix passed`. All test outputs and
SDK/cache/consumer artifacts are task-local in `/dev/shm`. A local pass is
not a hosted CI result.

The CI-S19 finishing commit records the independent correctness and security
review of the exact committed tree.
