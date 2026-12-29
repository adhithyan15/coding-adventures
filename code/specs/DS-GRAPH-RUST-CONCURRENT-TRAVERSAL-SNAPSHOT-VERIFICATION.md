# Rust ConcurrentGraph snapshot traversal: bounded verification

## Lineage and behavior

Priority-only commit `855bc7cfa05d486e076f5f4b36a2cba831430bbc` and separately
reviewed spec-first commit `dc50494f51a2aa1a376adb9a246f4b64ad5f66aa` follow the
independently verified owner
`warehouse/rust-concurrent-graph-current-main@7a1c9c46dea5a64545120ab5289bfb853b7e8e7f`.
At selection, main `12beaec34135981f9abe75526a0cd84ce8edea12` has the same
ordinary Graph (`b3165410`) and algorithm (`e9ee4ef3`) blobs; the owner
source is `5c50d8e9`. Only the opt-in owner gains `bfs_snapshot` and
`dfs_snapshot`. Each clones one Graph under the read lock, drops the guard,
then calls unchanged ordinary BFS/DFS on that detached state. Missing-start
GraphError and poisoned-lock errors remain distinct. No live TraversalGraph
implementation or ordinary Graph/algorithm change is included.

## Local evidence

- An independent BTree adjacency model checks both orders on all 64 three-node
  undirected edge masks per representation, including loops, reverse node
  registration, empty/NUL/non-ASCII labels and missing starts. A 64-seed by
  64-step action replay and a separate explicit 256-byte-seed by 16-step fuzz
  corpus per representation cover node/edge addition and removal. The
  four-call real-thread checker searches finite serial histories respecting
  response-before-invocation; 32 ready-barrier histories per representation
  and executed stale/skipped read negatives use the same acceptance predicate.
  A distinct writer and reader start together while a previously detached
  snapshot is traversed; its result remains stable after writer join, and a
  later owner traversal reflects the write. No guaranteed overlap on every
  iteration or all-schedule proof is claimed.
- Task-owned Rust 1.101.0 `cargo test --locked -p graph` passed 31 tests across
  the library and integration suites; exact log SHA-256
  `2b3e38cb4a1b982490f86d46b0bafc0b3506332de5fb8a19b2392f1b3d46a10f`.
  The explicit BUILD/BUILD_windows bounded fuzz lane also passed on Linux;
  log SHA-256 `ee7873f258b81da5b3b71b398d2edead63f64510038ea8436ad274d752477123`.
  `cargo clippy --locked -p graph --all-targets -- -D warnings` passed (log
  SHA-256 `da0736b2fac0b9f18ff937c2456cba75f176a4fca9beaaef93e09c94ebfaaac8`).
- A package-owned script copied the graph crate and local test-only path
  dependencies to a fresh temporary location. An offline external crate
  compiled against that copied source and checked both representations,
  missing-start errors, self-loops, zero weight, retained pre-write snapshot,
  post-write traversal and owned result mutation. Script/fixture/output
  SHA-256: `386f660bbc3998e66f369a05e7fb2a0e1f88d8ab9e092e6db65e43ef1078d14c` /
  `e84c8ca39a700ea8a0059c37dff64827183e1dd3646e17e8f53c0b9cf6b353ae` /
  `ea13c5575293e7d899ffd2a88c54f6e6979fd61c1dd252722fb6d13f8390711f`.

The Windows BUILD is a separate matching recipe reviewed on Linux; no native
Windows execution is claimed. Disposable full-tree source sim
`36793265ef59ef3d98d856a2296c32b4a351c254` had tree
`fd0b072f5ff7f77bdbf21a6a6001cec978b685a6`, exactly the initial staged
source/receipt tree, and a clean status. Node 24 compiled the doc-shard CLI;
scoped and global `--check` passed with empty logs (SHA-256
`e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`).
Boundary sync passed (log SHA-256
`7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`);
corpus validation passed 210 cases/328 files without a conformance run (log
SHA-256 `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).

Go 1.26.1 compiled the normal build tool (build log SHA-256
`28ca5144320ca3ef321ea4564eb5f4599045abc313daabfcbfe4a54051db6107`).
The normal validated feature-only plan on that exact source sim against spec
parent `dc50494f51a2aa1a376adb9a246f4b64ad5f66aa` discovered 6,535
packages, selected one changed and 991 affected, and passed orphan checks.
Twelve of 33 special jobs were true: Windows OS suites/recipes, ADJ stdlib,
capability cage, D18F/P/Q/T, Mosaic grammar regeneration, neural framework,
Rust grammar regeneration and SafeX Rust qualification. Log/JSON SHA-256:
`b8944b1144ae2cb9932d4df4764b9cf0b546adc4e7068b069b6d49d2cba1e69a` /
`0ab856afbff72130641f09e6ebc6a8d3aecaa0257e9250bae0bc262219c03e75`.
The normal combined plan against current main
`12beaec34135981f9abe75526a0cd84ce8edea12` discovered 6,535 packages,
selected two changed and 998 affected, and passed orphan checks. It selected
those 12 jobs plus human-language corpus (13/33). Log/JSON SHA-256:
`fd873759e1ae51d3852c9a51eb859164177a5fa721edc59cb55b5832c1d2d32b` /
`66f5ba6b1022e7b2a691776449cd8333df3338fce8094a99aa0b97622c7d9a79`.
The broad affected closure is source-backed: build-tool `repository_inputs.go`
registers `code/packages/rust/graph` among VOS tool inputs, and the Cargo
dependency path from VOS schedulers through vos-link, vos-manifest, lexer and
directed-graph reaches graph. These are planned CI selections, not executed
BUILDs or performance measurements. No Mosaic implementation was changed.

The unmerged owner stack lacks the current-main CI-S20 policy and baselines,
and a direct main merge conflicts in the inherited DS backlog. A disposable
integration-only merge `5444aa49806a82866b25047de5d52061744bcec0`
(tree `eca6065934161d02b457c842d273e1c7971cbfcf`) has parents exact
source sim `36793265ef59ef3d98d856a2296c32b4a351c254` and main
`12beaec34135981f9abe75526a0cd84ce8edea12`. Its only conflict was
resolved by taking the current-main backlog and adding exactly the two owner
and traversal rows (two added lines vs main); Rust graph blobs are unchanged
from the source sim. Current-main CI-S20 on that resolved integration tree
reported no new violations (log SHA-256
`84c750aae5cec6b7d5f30ccc638ec4f356e3eaf772547a01df55b7fac19b8e5b`),
with inherited Rust/Mosaic stale-baseline warnings. This is integration
evidence, not an exact-stack CI-S20 run or release-ready merge; a fresh restack
and full release preflight remain necessary. CI-S19 security, warehouse remote
verification, hosted CI, PR and merge remain pending. A finite SAT encoding
of the bounded graph, traversal state and four-call order is feasible; no
concurrency solver ran.
Independent correctness/security review passed exact staged tree
`f98146add91848721966919db0a865c1e5b06fb0`; CI-S19 history review and
warehouse remote verification remain pending.
No hardware effect or general linearizability claim is made, and no second
queue request was submitted while Java edge release occupies that queue.
