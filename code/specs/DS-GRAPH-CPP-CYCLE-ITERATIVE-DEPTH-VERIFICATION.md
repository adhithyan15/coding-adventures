# C++ graph iterative cycle verification

## Exact scope

This warehouse item starts from `main@12beaec34135981f9abe75526a0cd84ce8edea12`.
The spec and priority row were committed before source. The separate changelog
migration commit `e8100451df858539409cae2939e0e1994296a278` has reviewed
tree `09360d49a60e7436c30fa76f1081efaef1533f08`: the tracked C++ graph
monolith and rendered ranked shards both have SHA-256
`6913530464305fef3128b9c9a761cad41d64a5707ba7eea23dce0eda9d394ef0`.
There was no pre-existing legacy shard to delete. The feature changes only
the private cycle walker, package tests, a copied-header C++17 consumer,
README, and a new rank-80 changelog shard. The public API and both graph
representations remain unchanged.

The iterative walker keeps an owned sorted neighbor list and next index in
each heap frame, marks visited on push, skips the single undirected parent
edge, and reports self-loops or other visited neighbors as cycles. Matrix
neighbor lookup cost is unchanged. The explicit frame storage is O(V+E),
while ordered map/set operations and neighbor copying retain their costs.

## Independent and negative checks

- A separate ten-pair union-find model checks all 1,024 four-node edge masks
  under both registration orders and both representations, including loops
  and zero weights. It never derives expected cycles from `Graph` traversal.
- Sixty-four seeded 32-step mutation histories per representation and a distinct
  replayable 256-byte×16-action corpus per representation compare through the
  same acceptance predicate. Fabricated tree-as-cycle and skipped-cycle
  outcomes are rejected by that predicate. Direct tests cover empty graph,
  isolate, disconnected cycle, removal/re-addition, and a 12,000-edge list
  chain with a closing edge. The matrix is kept small to avoid quadratic
  allocation in the depth test.
- A controlled Linux/GCC predecessor probe compiled the exact pre-feature
  header (`graph.hpp@e52fa94a`, copied SHA-256 `0ba23366`) and the new header
  against the same 12,000-edge source (`depth_probe.cpp` SHA-256 `ce9b98c1`).
  With a 256 KiB process stack and core dumps disabled, the old binary exited
  139 and the new binary exited 0. The comparison log SHA-256 is `b5164236`.
  This demonstrates the prior call-stack failure in that controlled setup;
  it does not establish a universal depth limit.

## Exact local gates

The exact complete-tree disposable feature simulation is
`ce02a18a633475f4375714a70d7377627d26376b` at tree
`2d4bd8e897f98dd2e26a3c162ea29fd214e5853b`, with the migration parent
simulation `30c7465636eacb590e5250fcc19fe77efc34336b`. All package source
and documentation blobs in the staged feature match this tree; only this
receipt is added later. On Linux, the package's `sh BUILD` using available
GCC passed 121,851 checks with zero failures (log SHA-256 `ae577aef`). A
separate GCC AddressSanitizer/UndefinedBehaviorSanitizer run passed the same
121,851 checks (log SHA-256 `25e4cdee`). Clang was unavailable locally.

The package-owned consumer script copied the public header and fixture into
a fresh temporary directory, then compiled with C++17, warnings as errors,
and no repository header include path. Both representations passed path,
triangle, removal, self-loop, and zero-weight checks (consumer
log SHA-256 `0d931d43`). `BUILD_windows` is a reviewed recipe, not a native
Windows execution claim.

The compiled scoped and global doc-shard checks passed (global empty log
SHA-256 `e3b0c442`); CI-S20 reported no new violations (log SHA-256
`bab87e1b`). Repository source-boundary and corpus checks passed (log SHAs
`7f18a34b` and `7f97a48e`). These logs were run on the exact feature
simulation. The normal validated feature-only plan uses migration simulation
`30c74656` as its diff base: 6,538 packages discovered, one changed and two
affected (`cpp/graph` plus prerequisite `c/iso-harness`), orphan checks OK;
plan log/JSON SHAs are `c1aaf675`/`34f71660`. Of 33 special jobs, only
`neural-framework-conformance` is true. No neural-framework or iso-harness
source was edited: current NN49 selection is an affected-prerequisite
closure false positive. Its direct-input selector correction is separate
pre-PR work; this item does not alter the selector.

The normal validated combined plan against fresh
`main@05ca9ed6e0a076f39f086bc29c05bd34a4bc1eda` discovered 6,538
packages, two changed and ten affected, with orphan checks OK. Only
`human-language-corpus` and `neural-framework-conformance` are true among
33 special jobs (log/JSON SHAs `0434aa68`/`f2f00c22`). The corpus job is
selected by the shared doc-shard plan in the separate migration commit;
these counts describe planning, not ten executed BUILDs. Main changed 25
paths since the task base with no scoped overlap; `git merge-tree --write-tree`
produced clean tree `c364576a528e713dae788b65e7252d4880b2750b`
for the complete feature simulation.

An independent finite SAT encoding of edge-presence and union-find cycle
constraints is feasible, but no solver was run and no general proof is
claimed. Local checks bound the observed semantics and controlled depth
probe; hosted CI, selector correction, queue request, PR, and merge remain
pending. This branch is warehouse-only until those release conditions are
reviewed.

Independent correctness and security review passed at exact staged tree
`4cdb45cd0ea2f173f3d09834724ed0ec5d6004d7`; CI-S19 history review,
warehouse upload, and remote verification were pending at feature commit.
The exact implementation `c840789f53bd4607335a5047eb59d8ce21482253`
was later independently fetched from
`warehouse/cpp-graph-iterative-cycle-main` with tree `166957412adf237ec658a017f9e9b6e448ff229d`
and no local/remote blob difference. The separate NN49 selector fix, hosted
CI, PR, and merge remain pending.

The later four-document backlog/receipt update was evaluated separately on
disposable metadata simulation `39363d8403ec19047cced6b58eac1ba728627764`
at tree `bb5c4be1c266e1d0733a24c2477b16f5cb5c1a14`, diff-base the
remote-verified implementation `c840789f`. The normal validated plan found
6,538 packages, zero changed packages and 62 affected through the
repository-wide `unknown/products` input, with orphan checks OK; all 33
special jobs were false, including NN49 and the OS/Forme suites. Plan
log/JSON SHAs are `9576ea08`/`c83da269`. The final metadata tree differs
from that simulation only in this plan evidence account. The 62 affected
packages are planner selections, not executed BUILDs.

Independent metadata review passed at exact staged tree
`f3aa71b42363b92364d27093d723b0994d5453da`; the metadata CI-S19
history scan and final warehouse remote verification remain pending.
