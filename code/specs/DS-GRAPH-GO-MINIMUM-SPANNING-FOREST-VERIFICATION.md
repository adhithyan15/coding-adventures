# Go minimum spanning forest verification

## Delivery status

The Go graph MSF work is **READY LOCAL** as a current-main restack on
`ff3ef3f6f45ea1a7a82081e0f252c8e8a6dfefed`. This replays the API and
overflow-contract changes from historical candidate `add61b32a92177e34bf5b077d4adf7ccea11364e5`
and adds an explicit equal-weight orientation regression found during current-main
verification. The historical receipt's old base `2babe78508738099d3d18b6938b1056a4a1373f5`
is not an ancestor of current main; its test evidence was not reused.

Independent Luna review of the final local diff: **PASS**, no blocking findings.
This remains local evidence only: no commit, push, PR, hosted CI, or publication.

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

All checks used Go `1.24.12 linux/amd64` (the available toolchain; the module
declares Go 1.23). Task-owned `TMPDIR`, `GOTMPDIR`, `GOCACHE`, and `GOMODCACHE`
were under `/dev/shm`.

- `go vet ./...`: pass.
- `go build ./...`: pass.
- `go test -race ./... -cover`: pass; 95.3% statement coverage.
- `go test ./...`: 51 top-level test/fuzz functions pass, including three
  embedded MSF fuzz seeds.
- Exhaustive four-node oracle: all 729 absent/negative/positive edge states,
  each checked against both adjacency-list and adjacency-matrix graphs.
- Seeded K4 mutations: 120 replayable states from seed `0x4d5346`, each checked
  in both representations against independent subset enumeration.
- Native byte fuzz: 300 executions passed; byte-derived graphs contain at most
  five nodes and ten simple candidate edges. Three embedded seeds keep replay
  deterministic. No failing corpus was produced.
- Overflow tests cover positive overflow and a negative overflowing intermediate
  followed by a finite cancellation edge. The valid-but-heavier forest control
  confirms the independent oracle distinguishes a suboptimal candidate.
- Staged external consumer resolved the module through a local Go file proxy
  without a `replace` directive, then ran against disconnected, negative-weight,
  and isolate behavior successfully.

## SAT feasibility and limits

The bounded independent subset oracle is exact for its 729 four-node graph
states. No SAT/SMT claim is made. A SAT encoding could check a fixed finite graph
with a bounded edge-selection model, but it would not cover arbitrary graph
sizes or IEEE-754 accumulation/cancellation semantics without extra assumptions.
The exhaustive oracle plus independent seeded and byte-fuzz checks provide the
current bounded evidence.

## Environment and follow-up

The isolated checkout occupied 374 MiB, its task-owned Go build cache 186 MiB,
and module cache 236 KiB; `/dev/shm` had 4.2 GiB available after verification.
No allocation exceeded 1 GiB. The shared source checkout was not modified.

Backlog follow-up: investigate the existing general `Graph.Edges()` endpoint
orientation difference between adjacency-list and adjacency-matrix
representations. MSF canonicalizes a private edge slice and does not mutate the
graph or alter connected-only MST behavior.
