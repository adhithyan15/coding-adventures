# Bounded SAT evidence for Go neural forward compilation

The Go forward compiler must emit a dependency-respecting program for
an acyclic graph and reject a cyclic graph. The standalone
`code/programs/go/neural-forward-sat` verifier checks this contract using
the repository's SAT solver. It leaves the forward compiler and runtime
free of any solver dependency.

## Finite graph family

Each graph has an input `x` and three weighted-sum nodes `a`, `b`, and
`c`. Each weighted node gets an edge from `x` and a named output. A
six-bit mask selects each possible directed edge between distinct
weighted nodes, so there are 64 labeled topologies. The fixed edges
cannot introduce a cycle. Weights and inputs are bounded small
integers, which keeps the products and sums exact in binary64.

## Evidence and controls

Use nine Boolean variables, one for each pair of weighted node and
schedule position. Constrain each node to occupy exactly one position
and each position to contain exactly one node. For every selected edge
`u → v`, forbid every assignment where `u` occupies the same or a
later position than `v`.

Require SAT exactly when an independent enumeration of the six possible
orders finds a legal order. Replay every solver witness as a
permutation and verify every selected edge. Check that the compiler
agrees with this result, that its emitted weighted instructions respect
the selected edges, and that the VM's three observable outputs match an
independent integer evaluation. The graph without internal edges is a
satisfiable control, and a two-node cycle is an unsatisfiable one.

Inject the solver through a callable that takes only the finite CNF and
returns its result and optional witness. An unavailable solver, an
unknown result, a malformed witness, and an incorrect UNSAT result on a
known DAG all fail verification. A native Go fuzz target varies the
topology, weights, and input within the declared family.

The exhaustive claim covers all 64 topologies at fixed weights and
input. Fuzzing complements that check by varying values. The solver
does not emit a proof certificate here, so this is bounded solver evidence.
