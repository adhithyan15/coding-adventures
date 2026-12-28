# C++ graph shortest-path weight precondition verification

The C++ `shortest_path` API keeps its `vector<string>` success/disconnection
result, but now validates every stored graph edge first. Negative or non-finite
weights throw `ErrorKind::InvalidWeight`, including weights in disconnected
components and weights encountered when the query is same-node or has a missing
endpoint. Finite path-sum overflow remains separate from invalid edge weights.

The independent four-node oracle enumerates all simple paths using its own edge
list. It covers all 4,096 assignments of absent or weight 0, 1, or 3 to the six
possible edges, all 16 ordered endpoint pairs, and both graph representations.
It compares route reachability and total cost. Table-driven precedence cases
cover negative, positive infinity, negative infinity, and NaN on an unrelated
component for same-node, missing-endpoint, and present disconnected queries.
A deterministic seeded differential driver replays 20,000 small valid graph
histories per representation. The public-header consumer and a mutated-header
control check the invalid-weight error contract. The valid model uses weights
0..4; finite path-sum overflow is outside its scope and is not verified here.

Focused C++ tests passed 514,112 checks. The copied-header consumer passed, the
mutated-header control rejected the missing-precondition mutant, and the 20,000
GCC ASan/UBSan replay passed with seed `0x5A0F7A11`. The full fail-fast GCC 14.2 package BUILD passed with exit code 0. The final
focused suite passed 514,112 checks; consumer, mutation control, and sanitizer
replay passed. Independent correctness review passed, and CI-S19 security review passed for staged tree `b16d93024f10739a54aa90c4717293f72f21a09b`. No SAT or general proof is claimed.


Latest-main overlap: current main is `0c95abe053a4cc12c989d2c78720f714e5373e41`. Since root `40bd392b`, changed metadata paths are Go verification receipts, the TS coverage receipt, `VER-BACKLOG.md`, and the shared data-structures backlog; no C++ graph source/test or DT00 paths changed. The `09440b0e..9d30fbdb` advance was #23953 coverage/backlog metadata only. The later `9d30fbdb..0c95abe0` advance changes Rust EDSAC and SAFEX27 evidence plus lessons; it has no C++ graph, DT00, or data-structures-backlog paths. The candidate backlog is refreshed from exact main `9d30fbdb`, preserving all merged rows byte-for-byte, then appending the ten durable/local C++ graph rows from this stack including the shortest-path item.


## Post-push CI-S19 audit

The first warehouse commit is `648f74a90ff099e8dd559ffbcc710de8d9675d27` with tree `781026f0ba0acc4a323fd09be4b262fb6c99a157`. Its `Security-Review` trailer points to earlier staged tree `b16d93024f10739a54aa90c4717293f72f21a09b`, not the final committed tree. This follow-up records that audit and the exact tree to be reviewed before the CI-S19 finishing commit adds corrected `Warehouse-Ready` and `Security-Review` trailers. A task-owned credential-pattern scan of the first commit found no matches; `gitleaks` is unavailable.
