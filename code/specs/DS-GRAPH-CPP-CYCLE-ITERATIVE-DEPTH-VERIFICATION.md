# C++ graph iterative cycle restack verification

## Exact scope

This stacked warehouse item starts from independently verified
`warehouse/neural-conformance-direct-inputs-main@725a41fe0996896c33eab1ece20c3272a2b92a97`.
The priority and corrected DT00X spec commits preceded source. A separate
changelog migration commit `045e5e5d51bec705001b65a6a7577b92df8a4432`
has independently reviewed tree `8d954c199d631d1fd9e8f299e6598ae2758a8484`.
Its ranked shards render SHA-256
`6913530464305fef3128b9c9a761cad41d64a5707ba7eea23dce0eda9d394ef0`,
equal to the tracked selector-parent monolith. There was no legacy shard
deletion. Current-parent shared doc-shard metadata was changed only for the
C++ graph plan, ignored render, whitespace rule, and CI-S20 baseline row.

The feature copies six package blobs from the independently reviewed old
implementation `c840789f53bd4607335a5047eb59d8ce21482253`: the private
cycle walker in `graph.hpp@bede3d68`, `graph_test.cpp@8916e7b4`, README,
rank-80 shard, and copied-header consumer fixture/script. All six blob IDs
match exactly; the parent header/test/README blobs matched that old feature's
base. No public API, BUILD, BUILD_windows, NN49 selector, or shared VER row
is changed by the feature. A disposable full-tree feature simulation
`004063f277c5c73c78998e99138ea72a0b3621a6` has tree
`c377c843a884307bece3ccf438c7582e45bed3b1`, equal to the staged
six-package-path source tree before this receipt.

## Independent checks and bounded depth evidence

The separate ten-pair union-find model checks all 1,024 four-node edge masks
under both node-registration orders and both representations, including
self-loops and zero weights. Sixty-four seeded 32-step mutation histories per
representation and a separate 256-byte by 16-action replay corpus use the
same acceptance predicate. Fabricated tree-as-cycle and skipped-cycle
outcomes are rejected by that predicate. Direct tests include empty and
isolated graphs, disconnected cycles, removal/re-addition, and a 12,000-edge
list path with a closing edge; the depth test does not allocate a matrix.

The Linux package `sh BUILD` under available GCC passed 121,851 checks with
zero failures (log SHA-256 `ae577aef`). A separate GCC
AddressSanitizer/UndefinedBehaviorSanitizer run passed the same 121,851 checks
(`25e4cdee`). Clang was unavailable. The package-owned consumer script copied
the public header and fixture into an isolated temporary directory, compiled
strict C++17 with warnings as errors, and passed both representations
(`0d931d43`). A controlled GCC `-O0` probe used the exact predecessor header
(copied SHA-256 `0ba23366`) and new reviewed header on the same 12,000-edge
list path under a 256 KiB Linux stack: old exit 139, new exit 0 (summary log
SHA-256 `277cf65b`). This demonstrates one bounded depth failure, not arbitrary
graph-size or platform safety. BUILD_windows is a reviewed recipe; no native
Windows execution is claimed.

## Repository gates and release boundary

Compiled scoped and global doc-shard checks passed after regenerating the
ignored rank-80 rendered view (empty logs SHA-256 `e3b0c442`). CI-S20 had no
new violation, retaining inherited Rust baseline warnings (`bab87e1b`). The
source-boundary unit suite passed (`db589d01`). The current human-language
corpus-consumer gate **failed** on the exact feature simulation (`329a0b21`),
the exact NN49 selector parent (`7917389b`), and fresh
`main@1b9ae1463a32721588c3cc5cea8b4f8aecd180d9` (`a8262090`). Its text
scan treats a comment in `typescript/programs/engram-docs` explaining
`releases/latest` as a corpus reader. That component does not import or read
`code/learning/human-languages`; the gate and component blobs were unchanged
by the C++ feature. This inherited false positive requires a separate P0
gate correction with comment-only negative and real-read positive controls.
It is not recorded as a passing global gate or silently fixed in this C++ item.

A normal validated receipt-inclusive feature plan used disposable commit
`84cd39ad3c8f97447fae942259c898717d51eb29` with tree
`403609827e4c4d0531336302c97423f5b3603a91`, exactly the staged tree
before this evidence update, against migration simulation
`c6b14279ccf890bd101aa82dbdc3d0c7ec92c4ce`. It discovered 6,538 packages,
one changed and two affected (`cpp/graph` and its `c/iso-harness` BUILD
prerequisite), with orphan checks OK. All 33 special jobs, including NN49,
were false (log/JSON SHA-256 `cb11093a`/`2b08990c`). The combined normal plan
against fresh `main@1b9ae146` found three changed and 83 affected, with all
33 special jobs true because the inherited NN49 registry self-change is in
the stack (receipt-inclusive log/JSON `56f5ca1b`/`98a3916a`); orphan checks passed. The
complete feature/main merge-tree was clean at `0beb2ffc`, but no release
merge occurred. Plan counts are selections, not executed BUILD or CI jobs.
Independent final correctness/security review passed at exact staged tree
`964baa6eef8995d392617ecf7cbc6a63505410f6` for warehouse-only delivery.
CI-S19 passed for implementation `49667300f67c48df989108696c59842ca17a70da`,
and independent fresh remote verification matched its reviewed tree
`eacb520204a09e45cc725c27cfd1197858d334bb` with no blob difference.
The separate P0 corpus gate follow-up is recorded in `VER-BACKLOG.md`;
the failed gate and release hold remain unchanged.

A disposable metadata simulation `3ae8f7ecbcedbe5363d009de370bb1a2916f73dd`
has the exact staged three-doc tree `bcfd09728381a1ceea3b4fdb21e19f42e5f6c521`
on implementation parent `49667300f67c48df989108696c59842ca17a70da`.
Its normal validated docs-only plan discovered 6,538 packages, zero changed
and 62 affected through repository-wide unknown/products inputs, with orphan
checks OK. All 33 special jobs were false (log/JSON SHA-256
`0354fb53`/`9344e164`). These are planner selections, not executed BUILDs.
Independent final review passed the metadata-only staged tree
`db075dc2238a74d9eda321b6362e76f20eefcefe`; CI-S19 and final remote
verification of the metadata commit remain pending.

A finite SAT encoding of bounded edge presence and union-find cycle result
is feasible, but no solver or general proof was run. The corpus gate failure,
unmerged selector parent, fresh-main restack, hosted CI, PR, and merge are
pending release work. This is a warehouse-only integration branch; no
combined selector-and-C++ PR or second queue request is planned.
