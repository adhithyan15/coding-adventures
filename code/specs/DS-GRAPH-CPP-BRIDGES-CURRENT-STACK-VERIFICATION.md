# C++ graph Bridges current-stack verification

## Scope and source

This standalone C++17 `ca::graph::bridges(const Graph&)` header and its nine
focused feature files are extracted byte-for-byte from reviewed
`codex/cpp-graph-bridges-current-main@fd5c0ab4f3803249c97bdc77f9a240921de1b708`.
The source parent here is durable
`warehouse/cpp-biconnected-components-latest-main@6e8ea5d390da3b229a8fd96b2f89340e9e116caa`.
The parent's `graph.hpp` blob
`ac3cc30368a2d11854a17e2a20835380f36a7f3a` is unchanged by this item.
The extracted Bridges header SHA-256 is
`da7c3da46be404a3948a56d2fb510dc309d3ed340f64cddbebdad0a689582c84`.

The old feature branch had `graph.hpp` blob
`e52fa94a93875f11a179ced6a5fe9fbf1107b688`; the current warehouse
parent carries reviewed but unmerged shortest-path weight/overflow APIs.
The Bridges header uses only public `Graph.nodes()` and `Graph.neighbors()`;
it does not use those changed shortest functions or replay old iterator
ancestry. This item's BUILD additions are additive to the current warehouse
stack, while live main lacks that stack. Main advanced from `37a14337533bd06de3cf456284b0221023455f6f`
to as-of `69568569604790e77503c4393a823fc92236d17a` without C++ graph
package, DT00, this receipt, or data-structures backlog path changes.

`bridges` returns sorted canonical non-loop endpoint pairs whose removal
increases the connected-component count. It traverses every component,
ignores weights and properties, and treats the graph as simple (no parallel
edges). Its low-link frames are iterative, including an explicit
30,000-node adjacency-list chain regression.

## Independent bounded checks

The oracle counts connected components using a separate stack traversal,
removes each edge from a graph copy, and selects it only when component count
increases. It does not call the production low-link algorithm. For each
representation, all loop-inclusive one- through five-node topologies are
enumerated: `2 + 8 + 64 + 1,024 + 32,768 = 33,866` masks per representation.
The suite also checks 512 seeded six- through eighteen-node graphs per
representation, and directed empty, disconnected, path, cycle, loop, and
canonical-order controls. The 30,000-node path must return its 29,999 edges.

The byte model builds both representations from deterministic 1–128-byte
inputs and checks the same independent edge-removal criterion. GCC
AddressSanitizer and UndefinedBehaviorSanitizer replay 20,000 generated
inputs with seed `0x00B12D63`; seed plus byte index reproduces an input. A
copied-header external consumer checks the public API without a repository
include path. The new task-local negative-control gate mutates the actual
copied header to change low-link `>` to `>=` and to emit self-loops, then
requires the consumer to reject both; the old package test also rejects
faulty ancestor and loop classifiers. These are bounded checks, not a
general proof. SAT/SMT was not run; edge-removal and finite exhaustive
enumeration directly check this bounded topology domain.

## Gates and limits

GCC 14.2.0 `CXX=g++-14 bash -e ./BUILD` passed on this current stack. It
reported 105,452 base graph, 655,488 shortest-path, 206,329 vertex,
204,787 edge, 585,865 BCC, and 344,993 Bridges checks, all with zero
failures. The copied-header Bridges consumer passed, both actual header
mutants were rejected, and 20,000 bridge byte inputs passed under GCC
AddressSanitizer and UndefinedBehaviorSanitizer with seed `0x00B12D63`.
Inherited shortest, vertex, edge, and BCC replay lanes also passed.
Independent correctness and CI-S19 security review passed on the staged
source and bounded evidence. The warehouse finishing commit records the exact
reviewed tree. Native Windows,
Clang/libFuzzer, and a multi-compiler run are not claimed; BUILD_windows
records command-order integration only. This adds files inside the existing
C++ graph package, not a new package root. Hosted CI, merge and publication
are not claimed.
