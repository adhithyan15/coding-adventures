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

Initial base: live `origin/main` pin `722641dd00bcf31ad596f5a8224349cfde34e46b`,
rechecked before implementation. The initial scheduled pin was stale. Before
publication, live main was rechecked at `ff3ef3f6f45ea1a7a82081e0f252c8e8a6dfefed`.
The intervening commits had no changed-path overlap; merge-tree was clean. The
candidate was rebased to that main and is `5315756b`. Post-restack `go vet`,
`go build`, and race+coverage passed again (95.4% package statements;
`ArticulationPoints` 100%). A second five-second fuzz run passed 76,650
executions. Work was
performed in an isolated shallow sparse clone under `/dev/shm`; Go caches and
temporary state were also directed there. An initial full-history clone was
cancelled at 118 MiB checkout footprint before the shallow sparse clone was
created. The measured `/dev/shm` free space remained above 4.4 GiB, above the
250 MiB floor. No source checkout or Git ref/object was written in the shared
workspace after the initial required live-main fetch; that fetch is an
operational deviation recorded for attribution. No changes were made to the
independent Go Bridges work.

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

Independent Luna source review passed before commit. The reviewed source was
unchanged by the disjoint current-main restack. PR #23930 is open at head
`f43594757637ccf99d39e32d58a50ff5e3614985`; squash auto-merge is enabled, and
the CI and Human Languages Books workflows are queued. There is no hosted CI
pass, merge, or package-publication claim. The separate Go Bridges PR #23926
was not used as a base or modified.
