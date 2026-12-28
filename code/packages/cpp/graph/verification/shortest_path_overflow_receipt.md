# C++ checked shortest-path overflow verification

The additive `shortest_path_with_overflow` keeps the existing
`shortest_path` API and its vector result behavior. Both checked and legacy
queries validate every stored edge as finite and nonnegative before endpoint
handling. For a checked query, a finite route uses the same BFS/Dijkstra
selection and left-to-right binary64 additions as the legacy API; missing or
disconnected endpoints return an empty vector. `WeightOverflow` is raised only
when both endpoints exist, the topology connects them, and no simple route has
a finite accumulated binary64 cost. Finite alternate routes win. The legacy
function still returns an empty vector when all route sums overflow.

The independent simple-route oracle enumerates all 4,096 assignments of
absent, zero, one, or `DBL_MAX` weights to the six loop-inclusive edge slots of
three nodes. It checks all nine ordered endpoint pairs in both representations
(73,728 model/query comparisons), tracking topological reachability separately
from the best finite sum. Existing four-node finite-weight path assignments
remain in the focused suite. Explicit controls cover an overflow-only route,
a finite alternate, missing and disconnected endpoints, a binary64 midpoint
rounding case, and invalid-weight precedence for negative, NaN, and both
infinities (including a loop and a disconnected component).

The replayable seeded differential driver checks 20,000 bounded byte histories
with seed `0x0F10A11`; every history is evaluated in both representations and
against the independent route oracle. The copied-header public consumer passed,
and the temporary mutant that suppresses overflow classification was rejected.
The focused suite passed 655,488 checks. The full fail-fast GCC 14.2 package BUILD passed. An earlier inline wrapper
printed a zero marker but its session metadata said 1, so that result was
discarded. The corrected captured rerun recorded inner process status `0` after
all package commands completed. No SAT/SMT or general proof is
claimed. The model covers small simple paths and binary64 accumulation; it does
not prove the behavior of all graph sizes or all floating-point inputs.

## Exact-source evidence

- Base: reviewed durable weight-precondition commit
  `ab04ffb86df1b99ccd33f7f9ed4f44eee1453f09`.
- Main checked for overlap: `0c95abe053a4cc12c989d2c78720f714e5373e41`.
- Compiler: GCC 14.2.0, C++17, `-pedantic-errors -Wall -Wextra -Werror`. Header SHA-256: `15dd440072cdb166dab534d3e4cce07fba659c0e3e499792285bb142176bb026`.
- Focused package test: `sh tools/run_shortest_path_weight.sh`, 655,488 checks, 0 failed.
- Public copied-header consumer: `sh tools/public_shortest_path_overflow_consumer.sh`, passed.
- Mutation control: `sh tools/negative_shortest_path_overflow_controls.sh`, rejected the missing-overflow-classification mutant.
- Seeded sanitizer differential: `sh tools/fuzz_shortest_path_overflow_gcc.sh`, 20,000 histories passed under ASan/UBSan, seed `0x0F10A11`.
- Full package gate: `bash -e ./BUILD`, GCC 14.2, all graph unit suites, copied-header consumers, mutation controls and sanitizer drivers passed; corrected captured run inner exit code was `0`.
- Native Windows and hosted CI were not run.
