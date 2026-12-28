# C++ graph vertex-connectivity verification

## Scope and source

This adds `ca::graph::vertex_connectivity(const Graph&)`, returning the global
minimum number of non-endpoint vertices whose removal separates a pair of
surviving vertices in a connected simple undirected graph. Empty/singleton and
disconnected graphs return zero. Complete graphs return `V-1`, including K2=1.
Loops and weights are ignored; parallel edges are not representable.

The change is stacked on durable C++ edge-connectivity branch
`codex/cpp-graph-edge-connectivity-current-main` at
`b83629ab7d28bccc57c7c7e8562a45e6bd54247d`, whose root main is
`40bd392b4f67fb31944404b062a1cf8d62d88a33`. Latest main is
`c8d8a773fb3a1a32adb26424cd08a1e156069461`. The current-main changes since
the root base touch `DS-GRAPH-GO-ARTICULATION-POINTS-VERIFICATION.md`,
`DS-GRAPH-GO-MINIMUM-SPANNING-FOREST-VERIFICATION.md`, `VER-BACKLOG.md`, and
`data-structures-backlog.md`. The later `c18942ef..c8d8a773` main advance adds
only SAFEX31 fixed-width choice evidence and two lessons. C++ graph sources,
tests, and `DT00-graph.md` remain path-disjoint. The shared backlog includes C++ stack entries absent from this
mainline history. The Go #23930 merge and #23953 backlog reconciliation are
recorded for a later main restack; no broad unrelated source restack is included.

## Algorithm and independent oracle

The implementation checks connectivity first and returns zero if the graph is
disconnected. For each nonadjacent endpoint pair, it splits each graph vertex
into in/out nodes, gives internal vertex arcs capacity one, and gives endpoint
and graph-edge arcs capacity `V`. Deterministic Edmonds–Karp max-flow returns
the minimum internal-vertex separator for that endpoint pair. The smallest
value over pairs is returned. A complete graph has no nonadjacent pair and
returns `V-1`. Time is O(V³(V+E)²) across pairs using Edmonds–Karp; adjacency
and flow-network storage is O(V²+E).

The independent oracle builds its own adjacency matrix from the generated edge
list, enumerates vertex-removal subsets that exclude each endpoint pair, and
uses a separate queue-based BFS to find the smallest separating subset. Both
representations and forward/reversed node and edge insertion histories are
checked. Exhaustive coverage includes all `2 + 8 + 64 + 1,024 + 32,768 =
33,866` loop-inclusive topologies for one through five vertices per
representation. A fixed seed checks 512 six-to-ten-vertex graphs per
representation. Fixtures include empty/singleton/loop-only, K2, path, cycle,
K6, disconnected, and figure-eight graphs. The copied-header consumer checks
both representations. Actual wrong-count and zero-separator-capacity mutants
are rejected by that consumer. GCC ASan/UBSan runs 20,000 replayable byte
inputs (`0xA17C0A11`) on both representations and both insertion histories,
with two through eight vertices per generated graph.

## Gates and limits

GCC 14.2.0 is available. The public header SHA-256 is
`886941781a536c51e92699adae3cffde1256b21a1b11bd4e5fb2cbed170987f6`. The strict
C++ vertex suite passes 206,329 checks with zero failures. The copied-header consumer passes, both mutant controls are
rejected, and the 20,000-input ASan/UBSan replay passes. The recreated exact candidate passed the full fail-fast package gate with
`TMPDIR=/dev/shm/cpp-vertex-connectivity-tmp bash -e BUILD` (exit 0). All C++
graph groups passed, including the vertex suite (206,329 checks, zero failures),
copied-header consumers, 20,000-input ASan/UBSan replays, and actual mutant
controls. Clang, native Windows, hosted CI, SAT/SMT, and a
general proof are not claimed. The bounded oracle and replay evidence are not a
proof over arbitrary graph sizes.

Independent review passed for staged tree `48a41b83916e9f2bcd7045d43bae16a8a594a761`; implementation commit `3f0505f7646bf33183cdb1abeb0211d1cc8d7613` is durable on `codex/cpp-graph-vertex-connectivity-current-main`. No PR was opened.
