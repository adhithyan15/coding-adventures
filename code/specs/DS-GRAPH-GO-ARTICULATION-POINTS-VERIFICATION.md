# Go graph articulation points verification

## Scope and candidate

`ArticulationPoints(*Graph) []string` returns cut vertices in lexical order.
It covers disconnected graphs, isolates, and self-loops. The implementation uses
Tarjan low-link traversal with the DFS root-child rule. It reads the concrete
list or matrix representation directly, so traversal work is O(V+E) for lists
and O(V²) for matrices; sorting the A returned vertices adds O(A log A). The
adjacency-list map iteration order can vary, but the returned set is sorted.
Go's growing goroutine stack handled a 10,000-vertex list chain in the bounded
stress case; the matrix deep-chain case uses 1,000 vertices because the matrix
itself is quadratic in storage. Nil graph behavior follows existing package
conventions and panics on dereference; no new error result was introduced.

The current staged restack candidate merges PR #23930's hosted head
`1814dba398d978bb09f9507854fc1b53a7a77a67` (first parent) with current main
`6b6203e1d578881d50059bdc34cea3c3a6e306ea` (second parent). Main contains the
merged Go Bridges work from #23926; the staged tree preserves both graph
algorithms, their tests, docs, and verification receipts. The merge is not yet
committed or pushed. Exact-source `bash BUILD` passed on Go 1.26.1, including
vet, build, race+coverage (95.6% package statements), and all six bounded fuzz
commands; `ArticulationPoints` remains fully covered. Task-owned Go caches and
temporary directories were under `/dev/shm`. An initial attempt used `/tmp`
while the overlay had no free space and the fuzz worker received SIGBUS; the
successful exact rerun routed `TMPDIR` and `GOTMPDIR` to `/dev/shm`.

## Evidence

- `go test ./...` passed. It exhaustively enumerates all 1,024 simple labeled
  five-vertex graphs in each representation (2,048 graph cases), comparing
  against a separate vertex-deletion/component-count oracle. The matrix nodes
  are inserted in reverse lexical order to test output-order independence.
- The oracle is checked by a wrong-result negative control: an empty result
  disagrees on a five-vertex path. Tests cover isolates, a self-loop, and a
  disconnected path component.
- A fixed LCG corpus replays 512 deterministic byte-derived cases per
  representation, with at most five vertices. `FuzzArticulationPointBytes`
  also exposes the byte decoder to Go fuzzing; a five-second, one-worker run
  passed 83,317 executions and retained 21 new interesting inputs in Go's
  external fuzz cache.
- A 10,000-vertex adjacency-list chain and a 1,000-vertex adjacency-matrix
  chain passed. The output contained every internal chain vertex in lexical
  order.
- `go vet ./...`, `go build ./...`, and `go test -race -coverprofile=... ./...`
  passed. Package coverage was 95.4% of statements; `ArticulationPoints` was
  100.0% covered.
- A fresh staged copy of the package was imported by an external module and
  built and run. Its matrix path `a-b-c` consumer printed `[b]`.

## Finite evidence and limits

The exhaustive domain is every simple undirected graph on five labeled
vertices, in both representations. It proves agreement only for those finite
cases, not general algorithm correctness. The vertex-deletion oracle is
algorithmically separate from low-link traversal and uses BFS component counts.
The deterministic corpus and coverage-guided fuzz run add bounded evidence but
do not prove all byte inputs.

An SMT model over Boolean edge variables and per-vertex reachability after
deletion is feasible for five vertices; exhaustive enumeration already checks
all 1,024 labeled simple graphs directly. No SAT/SMT solver is installed in
this environment, and no solver result or general proof is claimed.

## Attribution and status

Independent Luna source review passed before the current restack. PR #23930
remains open at remote head
`1814dba398d978bb09f9507854fc1b53a7a77a67`; the staged candidate has not been
pushed, so the prior hosted CI state applies only to that old head. No hosted
CI pass for the staged candidate, merge, or package-publication is claimed.
