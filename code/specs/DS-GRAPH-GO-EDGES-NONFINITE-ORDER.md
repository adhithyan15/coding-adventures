# Go graph `Edges()` bitwise weight order

## Scope

`Graph.Edges()` returns one edge per unordered endpoint pair, canonicalizing
the endpoints lexically. Its result order is the ascending total order of each
stored binary64 weight's **raw bits**, then canonical left endpoint, then right
endpoint. The weight returned in each `WeightedEdge` retains its original bits.
This applies equally to adjacency lists and matrices, independent of insertion
order. It does not change mutation methods or checked weighted algorithms.

For bits `b`, the ordering key is `^b` if the sign bit is set, and `b` with the
sign bit set otherwise. In increasing order this places negative NaN patterns
(reverse raw payload order), negative infinity, negative finite values, `-0`,
`+0`, positive finite values, positive infinity, then positive NaN patterns
(raw payload order). Distinct NaN encodings remain distinct; equal bit patterns
are ordered by the canonical endpoints. This is a deterministic bitwise order,
not a numerical comparison of NaNs.

Legacy `AddEdge` and `SetEdgeProperty` normalize either signed zero to weight
one. Consequently, signed-zero ordering is a comparator contract, but callers
cannot currently store either zero through the public mutation methods. No
zero-weight API change is included here.

## Verification boundary

The package check compares both representations against an independently
written sign-and-raw-bits comparator over all three-edge assignments from
twelve representative nonzero patterns, including quiet and signaling NaNs
of both signs, six edge insertion orders, two node insertion orders and two
representations: 41,472 graph instances. It compares returned weight bits, repeats enumeration, and
checks original edge weight bits afterward. A replayable Go byte fuzz target
covers these properties with further inputs. A separate local-replace external
Go module consumer checks public output and NaN payload retention; this does
not establish a tagged or proxy-installed package. Pinned Go vet/build/race and
coverage checks validate the package source. These are bounded checks, not a
proof over all binary64 bit patterns; SAT solving would add little to this
direct bit-transform contract and is not claimed.
