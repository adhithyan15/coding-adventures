# C++ graph biconnected-components verification

## Scope and base

This C++17 addition exposes `ca::graph::biconnected_components(const Graph&)`
as sorted vertex sets for vertex-biconnected edge blocks. It is stacked on
reviewed two-edge-components branch `69b94af0f9db7e4402812f7e021a06dd032f4ed1`,
rooted at main `40bd392b4f67fb31944404b062a1cf8d62d88a33`. Live main later advanced through `d003dc92549a7cffe21e8d4f7d66ed39441020f6`
to `3e964fd4eb727cf94ed1d4bf3698eadf4aca18c5` (parent
`3e2bd54fd966596baa3e714a5dcb9be9bf0da27d`). Both advancement commits have
empty changed-path intersections with the C++ graph package, `DT00-graph.md`,
and the data-structures backlog.

Articulation vertices may occur in multiple blocks. Bridges form two-vertex
blocks. Nodes without non-loop edges, including loop-only nodes, are singleton
blocks. Self-loops are ignored for block formation. The graph does not
represent parallel edges. Production uses iterative Tarjan low-link frames and
an edge stack.

## Independent models and bounded coverage

For every loop-inclusive topology with 1–5 nodes in both representations, the
oracle enumerates non-loop edge subsets that form one simple cycle. It unions
edge IDs only when they co-occur in the same simple cycle, leaving bridge edges
as separate one-edge blocks; edges that only meet at an articulation vertex
are not unioned. Nodes without non-loop edges become singleton blocks. The
mask counts are `2 + 8 + 64 + 1,024 + 32,768 = 33,866` per representation.

The suite also checks 512 seeded sparse 6–8 node graphs per representation
(seed `0x0B1C0A11`) against a separate DFS simple-cycle enumerator, a figure
8, cycle with bridge tail and loop, root-child cases, disconnected edges, and
isolates. A 30,000-node adjacency-list path must produce exactly 29,999
 two-vertex bridge blocks. Output is checked for ordering, repeatability, and
exact oracle parity.

The byte model enumerates cycle edge subsets for inputs constructing graphs of
up to five nodes in both representations. GCC ASan/UBSan ran 20,000 replayable
inputs with seed `0x0B1C0A11`; all passed. The copied-header consumer passed.
Temporary mutants changing the low-link root threshold and omitting tree-edge
IDs from the edge stack were both rejected by the figure-eight consumer.

## Gates and limits

GCC 14.2.0 `sh BUILD` passed with strict C++17 flags. The package reported
105,452 base graph checks, 115,720 iterator checks, 344,993 Bridges checks,
137,529 articulation checks, 68,771 bipartite checks, 145,045 Euler checks,
705,729 two-edge-component checks, and 585,865 biconnected-component checks;
all had zero failures. The copied-header consumer passed; GCC ASan/UBSan passed
20,000 replay inputs (seed `0x0B1C0A11`); both root-threshold and tree-edge
stack mutants were rejected. The header SHA-256 is
`d366fe949c5af6fc7e8170e547c3848cbba8528deab96a900df840e6744ca130`.

Clang and native Windows were not run. The sparse clone does not include
`code/scripts/build_tool_conformance.py`, so boundary sync is not run; this adds
files inside the existing C++ graph package and does not add a package root. No
SAT/SMT or general proof is claimed. These checks are bounded evidence, not a
proof.
