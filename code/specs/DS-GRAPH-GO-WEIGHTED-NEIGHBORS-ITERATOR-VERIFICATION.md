# Go snapshot weighted-neighbor iterator: bounded verification

## Source and contract

The reviewed [DT00U contract](DT00U-go-graph-snapshot-weighted-neighbors-iterator.md)
was committed separately at `237d805b8dcf7757ed9951fcd8e67f0d400d477c` after the
P1 planning row `f52cc8e8b631973e0cc634490e2195b37bf535a4`. The source
base is the independently verified integrated neighbor/Edges branch
`warehouse/go-graph-edges-parity-neighbors-stack@9fc63e6da507ea731b08beed8786b15d24f4f129`;
fresh main at selection was `ee48691e18c34f8da1386fcf86b0e6460a726f5b`.
The feature changes only the opt-in snapshot API: it materializes an owned,
lexically sorted sequence of `WeightedNeighbor{Node, Weight}` values from one
detached weighted-neighbor read. Missing-node error type, node and message
match the existing method; an isolated node has a non-nil empty cursor.
`Graph` and `ConcurrentGraph` sequential/synchronized APIs are unchanged.

## Local evidence

- Independent model in `weighted_neighbor_iterator_test.go`: 729 three-node
  states per representation with absent/default-one/two-weight pair choices,
  including self-loops; 256 fixed 64-byte histories per representation,
  checking up to 64 operations; replayable fuzz seeds and a 512-execution BUILD
  target. Direct and replay cases additionally use weight five. One acceptance
  predicate checks positive results and executed skipped-neighbor,
  stale-weight and missing-node negatives. The ready-barrier real-thread case
  traverses two distinct old-snapshot iterators while a writer changes the
  owner, then checks a post-write snapshot after writer response.
- Official Go 1.26.1 Linux `BUILD` passed `go vet`, full race/coverage tests,
  `go build` and all existing fuzz targets plus the new 512-execution target.
  Its exact log SHA-256 is
  `414f9c04d133474c727949ea83b976964ee1dff32f973e5a97e8879a0279e37d`;
  race-enabled statement coverage was 96.5%. An uncached `-race -count=1`
  rerun passed at the same coverage, log SHA-256
  `21df27d6815a82cffe10a0e32a23d0e0ac9cb9e877062bae47305433307f037f`.
- A fresh external module with `GOWORK=off`, `GOPROXY=off`, `GOSUMDB=off`,
  readonly vet/run and a local module replacement passed for both graph
  representations. Fixture SHA-256 is
  `50d3e3695c86357b126217eaf9bee584d7e6eb2e0d2ca650883e07f38456660b`,
  script SHA-256 is
  `fc26774a23d669dabb8957a909d6334e03de53a275b14465dfb2a2b9a36df6a5`,
  and output log SHA-256 is
  `1439a8fc20f5477b199fadf86c9f330edc292cf3ddefe01962e45b6d8a899d55`.
- `BUILD_windows` has the same new fuzz recipe, reviewed as text on Linux;
  native Windows execution has not occurred. The disposable complete-tree sim
  commit `704fe63a37288e939568cd890bcf9f7911ce1b77` has tree
  `44e9ee5f1816c93ce482acc81665a4cf336634fb`, exact with the initially
  staged source/docs. Compiled scoped and global doc-shard `--check` passed
  with empty logs (SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`).
  CI-S20 found no new violations (log SHA-256
  `ee6273696508e0ddcb3dea15277288e3655b7f541eb228894f4f4759a6453ab5`),
  `sync-boundary --check` passed (log SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`),
  and `validate-corpus` reported valid, 210 cases/328 files and no conformance
  run (log SHA-256
  `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
  Normal validated full-tree feature plan against spec parent `237d805b`
  discovered 6,537 packages, marked one changed/three affected, passed orphan
  checks and selected only `build-windows-recipes` of 33 special jobs because
  `BUILD_windows` text changed. Log SHA-256 is
  `05b2ef91ac4b179b7184dc1fc0960d25efe35a2ba2c459321b4d6b1f526d1a93`;
  JSON SHA-256 is
  `0971e047f5155904ca1ade72553344f50bd7db1833db39ad94fdd1d322b9a1e5`.
  The combined plan against reconfirmed current main `ee48691e` discovered
  6,537 packages, marked two changed/11 affected, passed orphan checks and
  selected only `build-windows-recipes` and `human-language-corpus` of 33
  special jobs. The latter reflects stacked repository-input documentation
  history, not this feature-only diff or an executed corpus build. Combined
  log SHA-256 is
  `ea1c6c12b7757839d83763d6939b9eecf865615395d23d2cdec7fde96823f758`;
  JSON SHA-256 is
  `98aff7b788fb0cd47fb1e92b7aa10b574b8e0b35e85cd55aa5513ac30fc0e597`.
  Affected packages are a planning closure, not three or 11 executed BUILDs.
  Independent correctness and changed-content security review passed at exact
  staged tree `e78992966b1689ae40e1137aaeedad3b6b05da26`. CI-S19
  exact-history review and remote warehouse verification are pending.

The finite state/history checks are bounded. A finite SAT encoding of edge
presence, selected finite weights and cursor index is feasible, but no solver
ran; no global proof, arbitrary schedule, non-finite-weight ordering or
hardware-cache-effect claim follows. Advancing one iterator pointer
concurrently is unsupported. The stack is not release-ready until its
predecessors merge and it is restacked; no hosted CI, PR or merge is claimed.
