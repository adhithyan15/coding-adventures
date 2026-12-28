# C++ additive shortest-path overflow — current-main verification

## Exact source and contract

This item is stacked on the C++ stored-weight precondition in this same current-main candidate. The source header blob is `ac3cc30368a2d11854a17e2a20835380f36a7f3a`, identical to the previously reviewed `warehouse/cpp-shortest-path-overflow-20261228@5d41088d17eb76c0e79fdb4b0f6074537a0423e4` header. The parent weight delta is from reviewed `ab04ffb86df1b99ccd33f7f9ed4f44eee1453f09`; current-main selection is `faa2a754c262c5a683cdf6eb92e7dd7070806ddd`. This branch applies only the two shortest-path deltas, not the earlier unmerged C++ vertex-connectivity stack.

`shortest_path_with_overflow` is additive. Both checked and legacy queries reject any stored negative or non-finite weight before endpoint shortcuts. A finite route follows the existing BFS/Dijkstra selection and left-to-right binary64 additions. Missing or disconnected endpoints return an empty vector. `ErrorKind::WeightOverflow` occurs only when endpoints exist, a topological route exists, and no accumulated route cost remains finite. A finite alternative wins. Legacy `shortest_path` keeps its vector result, including empty on all-overflow paths.

## Local verification

`CXX=g++-14 bash -e ./BUILD` passed under GCC 14.2.0, including the combined focused shortest-path suite (655,488 checks, zero failures), copied-header overflow consumer, executed missing-overflow-classification mutant (rejected), and 20,000 ASan/UBSan differential histories with seed `0x0F10A11`. The baseline ISO harness reported 105,452 checks, zero failures. The byte-history driver accepts replay files as arguments. Only the Windows command order was updated; native Windows execution is not claimed.

The independent route oracle enumerates 4,096 assignments of absent/0/1/`DBL_MAX` to six loop-inclusive edge slots of three nodes. For each it checks all nine ordered queries and both representations: 73,728 bounded model/query comparisons. It tracks topological reachability separately from the minimum finite left-to-right binary64 route cost. Directed controls cover an overflow-only route, finite alternative, disconnected/missing queries, midpoint rounding, and invalid-weight precedence for negative, NaN and both infinities, including loops and disconnected components. The replayable seeded differential driver checks both representations against its raw-byte route oracle.

This finite-domain model and sanitizer replay do not prove the API for all graph sizes or binary64 values. SAT/SMT binary64 reasoning is possible in principle, but no solver run is claimed; the bounded oracle is the evidence here. Hosted CI, PR merge and package publication are not claimed. Independent exact-tree correctness and CI-S19 security review passed for the staged source/tests; the finishing commit will pin the final reviewed tree after this receipt update.
