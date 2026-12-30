# Go neural forward SAT evidence

This verification package exhaustively checks Go forward compilation on
all 64 edge topologies among three weighted nodes. The input and named
outputs are wired identically for each topology.

The repository SAT solver independently answers whether a topological order
exists. The verifier replays SAT witness orders, checks them against a
permutation oracle, and compares the compiled program's three outputs
against exact small-integer arithmetic. The fixed case set has 25 acyclic
and 39 cyclic topologies.

The verifier receives its solver as a function. Tests inject temporary
failures, unknown results, invalid witnesses, and a false UNSAT response,
then exercise a successful retry. Native Go fuzzing varies the topology,
small integer weights, and input. The solver stays outside the compiler
and runtime packages.

Run the three commands in `BUILD` from this directory. The formal claim
is limited to the finite family in the
[forward order specification](../../../specs/NN-go-forward-order-sat.md).
