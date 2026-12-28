# TypeScript graph path sum range verification

## Candidate and contract

Candidate base is live `origin/main` at
`d3779904d4b1877921577aafa5b6ae5df5fee814`; merged graph scope #23793 at
`19ef7fad40906c66b2cd95bb830472e4bd8bc62b` is an ancestor. Changes are
limited to shortest-path overflow behavior, its tests, this profile/receipt,
and backlog reconciliation. No package roots or public type signatures
changed.

For finite nonnegative stored edge weights, `shortestPath` returns a minimum
finite-sum route. Missing endpoints or no topological route return `[]`. If
the endpoints exist, a route exists, and all route sums become binary64
`Infinity`, it throws `RangeError`. Any finite alternative wins. Same-node
queries return `[node]`.

## Local checks

From `code/packages/typescript/graph`, `TMPDIR` and `npm_config_cache` pointed
into `/dev/shm/ts-path-sum-range`; `bash BUILD` passed on Node 24.22.3. It
reported 133 tests passed, 0 failed, with source-scoped coverage of 98.53%
lines, 96.28% branches, and 100% functions.

Tests include both graph representations, overflow-only route, finite
alternative, missing/disconnected cases, and same-node. The exhaustive model
enumerates all 27 assignments of the three undirected edges on three nodes
from `{absent, 1, Number.MAX_VALUE}` for each representation. Its oracle builds
independent adjacency maps directly from the assignment, enumerates simple
routes, and computes reachability and minimum finite costs without calling
graph neighbor APIs. This is 54 representation/case checks over that bounded
domain, not a general graph proof or fuzz campaign.

A fresh consumer installed the candidate graph tarball and linked disjoint-set
tarball from local files under `/dev/shm`. Strict NodeNext ESM compilation
passed with `strict: true` and `skipLibCheck: false`. Runtime checks confirmed
overflow-only `RangeError`, finite alternate selection, same-node, and
disconnected behavior. Candidate artifacts:

| Package | Local tarball SHA-256 |
| --- | --- |
| `@coding-adventures/graph@0.1.0` | `9b2f0e215973fe2c723d55e75f3cfc3182a32311c5e1566a1e5c3e185d2e2e6e` |
| `@coding-adventures/disjoint-set@0.1.0` | `c9f5a7ac02a701c3d384959ae79276897abd34eefbd105a77dff9a7416f982ff` |

`git diff --check` passed. The overlay had no free space, so the clone,
dependency cache, scratch consumer, and generated artifacts stayed under
`/dev/shm`; available shared memory remained about 2.2 GiB, above the 250 MiB
floor. No source overlay files or `.codex` files were changed.

## SAT feasibility and limits

An exact bounded encoding is feasible using SMT-LIB IEEE-754 binary64
floating-point addition and `isInfinite`, with the three possible edge states
encoded as finite constants or absent. Z3 and CVC5 are not installed in this
environment, so no solver run or SAT proof is claimed; exhaustive enumeration
covers the stated 27-assignment model instead. Finite binary64 rounding and
other graph sizes remain outside this numeric policy's proof scope. No hosted
CI, publication, push, or PR is claimed.
