# VER-CI-NN49 direct-input selector current-main restack

## Source boundary

This branch starts at `main@f7627c1b1991a61c8008d55159dbaf6bf846ed7a`.
Its `ci-gates.json@8e8d6a34`, `cigates_test.go@eb68784f` and
`neural_framework_test.go@b4b3b843` equal the parents of the independently
reviewed selector implementation `e8fd4c4432c` in
`warehouse/neural-conformance-direct-inputs-main@725a41fe`. Transplant only
that implementation's NN49 selector and regression behavior. Do not replay
its older main ancestry, overwrite current unrelated gate entries, or alter
Graph, workflow or BUILD source. The current Rust Graph cycle restack is a
separate reviewed warehouse branch `warehouse/rust-graph-iterative-cycle-current-main@ff750590`.

## Selection contract

Remove only `neural-framework-conformance`'s broad affected-package clause.
Retain its direct path selectors for neural, matrix, float, bounded-JSON and
C iso-harness source; NN49 tests, validators, fixtures, registry and workflows.
Keep every other gate, force and registry self-change behavior, and the build
tool's prerequisite-closed package BUILD scheduling unchanged.

A Rust Graph or C++ Graph-only source/BUILD change may affect an NN49 package
through dependency closure but must not select the optional NN49 job without a
direct NN49 input. Direct neural, matrix, harness, fixture, validator, workflow
and registry inputs must select it, including with an empty affected-package
map where the path clause suffices. Force or unknown-diff mode selects it.
The one intentional path-only job exception must not weaken the general
registry invariant for other jobs. Test the production evaluator, including
an executed historical-registry false-positive negative control.

## Verification and release boundary

- Review exact old/current source blobs, priority and this specification before
  selector edits. Check the staged selector/test tree independently before
  commit. Preserve the exact direct-path list and all current unrelated JSON.
- Run focused and full Go build-tool tests and `go vet`. Validate normal
  complete-tree plans for Rust Graph and C++ Graph-only negatives, direct NN49
  source/fixture positives, and registry self-change. Record all 33 special
  flags, package/affected counts, no fallback, orphan status and plan hashes.
  Registry self-change may select every special gate; disclose it.
- Run global compiled document-shard, CI-S20, build-tool boundary and exact
  human-language corpus checks. Where the exact stack inherits the corpus
  detector failure, evaluate a disposable merge with the reviewed P0 fix and
  keep that simulation distinct from an exact-stack pass.
- Check final-head mergeability and CI-S19 security/trigger/private/PR gates,
  then push only the independently reviewed SHA to the warehouse. Run exact
  preflight on the fetched remote head and submit one formal queue request
  after the corpus prerequisite through the coordinator; do not open a PR.
  The Rust Graph cycle branch may be sequenced after this selector to avoid
  redundant NN49 CI, but this selector is a CI cost correction rather than a
  functional graph dependency.

The finite selector table could be encoded in SAT, but these checks use the
production evaluator and complete-tree planner. They do not prove arbitrary
repository behavior or claim a SAT proof, native Windows execution, hosted CI,
PR, merge, or publication.
