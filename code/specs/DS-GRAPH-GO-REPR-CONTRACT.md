# Go graph representation constructor contract

`GraphRepr` is a named string type, so callers can pass values beyond the two
package constants. `New(repr) *Graph` and `NewConcurrentGraph(repr)` retain
their existing compatibility behavior:

| Input | Stored representation | Reported `Repr()` |
| --- | --- | --- |
| `""` | adjacency list | `AdjacencyList` |
| `AdjacencyList` | adjacency list | `AdjacencyList` |
| `AdjacencyMatrix` | adjacency matrix | `AdjacencyMatrix` |
| any other string | adjacency matrix | original string |

The last row follows the package's existing non-list branches. It is a legacy
fallback, not a recommended way to request matrix storage. It can cause
`Repr()` to name a value other than either supported constant. No panic is
introduced for this case.

`NewChecked(repr) (*Graph, error)` accepts the first three rows (including the
empty alias) and rejects all others with the fixed `ErrInvalidGraphRepr`
sentinel. The error does not echo arbitrary input, so its size stays bounded.
On failure it returns a nil graph and creates no observable state. A
successful graph reports one of the two constants and uses its named
storage. `NewConcurrentGraphChecked` delegates validation and the empty-list
default to `NewChecked`, then gives the successfully constructed graph to
the concurrent owner. Invalid input returns a nil concurrent graph and
the same fixed `ErrInvalidGraphRepr` sentinel, without echoing the input.
Existing `New` and `NewConcurrentGraph` behavior is unchanged.

Table-driven tests cover all four input classes and exercise node/edge
operations to distinguish list from matrix storage. A separate external Go
module imports the public API. This is bounded interface evidence, not a
proof about all call sequences or a registry publication claim. SAT solving
does not add useful evidence for this finite four-class input contract.
