# VER-CI-NN49: select optional conformance from direct inputs

## Source boundary

This main-rooted fix starts at `main@05ca9ed6e0a076f39f086bc29c05bd34a4bc1eda`.
The current `ci-gates.json@8e8d6a34` NN49 block still has a 16-package
affected clause and a direct path clause. The current
`neural_framework_test.go@b4b3b843` equals the pre-fix historical blob;
`cigates_test.go@eb68784f` has unrelated later changes. The reviewed
historical candidate `warehouse/neural-conformance-direct-path-cpp-stack@f9f3be2877988729c0e93c8e2bbe5f9a3bbb3e7b`
is source material only. Transplant its NN49 behavior narrowly onto current
main; do not replay its C++ graph ancestry or overwrite current test/registry
blobs. The C++ iterative-cycle implementation is a separate warehouse item.

## Selection contract

Delete only NN49's affected-package clause. Retain its exact direct path
selectors for native neural frameworks, matrix/float/bounded-JSON libraries,
the C iso-harness, validators/tests, the NN49 fixture, the registry, and
workflows. This changes only optional NN49 job selection. Keep the build tool's
prerequisite-closed BUILD package plan and every other CI gate unchanged.
An unrelated `cpp/graph` source or BUILD change can affect `c/iso-harness`
through a BUILD dependency but must not select NN49 without a direct NN49
path. A direct neural, matrix or harness source change must select NN49 even
with an empty affected package map. Fixture, validator, workflow and registry
self-changes also select NN49. Force/unknown-diff mode selects it.

The general registry test may permit this one intentionally path-only job
gate, while continuing to require direct path clauses for every job gate
and package clauses for the others. Add a current-context regression that
exercises the production evaluator with affected `cpp/graph` plus
`c/iso-harness`, graph source and BUILD negatives, and direct-input positives.
Do not replace native conformance BUILD execution with a selector test.

## Verification and release boundary

- Run focused and full Go `internal/cigates` tests, full build-tool unit tests,
  `go vet`, and a bounded negative-control check that the old registry would
  select NN49 for the C++ graph-only input while the new registry rejects it.
- In a complete disposable tree, run normal validated build-tool plans for a
  C++ graph-only source/BUILD diff, direct neural/matrix/harness and fixture
  inputs, and registry self-change. Check the exact selected special-job flags
  and that graph BUILD prerequisites remain scheduled. A selector self-change
  may legitimately select all registered special jobs once; disclose that
  cost instead of suppressing it.
- Run compiled global doc-shard, CI-S20, repository boundary and corpus checks
  on the exact complete tree; record log and plan hashes. A copied client is
  not meaningful for this internal selector. Native Windows and the NN49
  six-language conformance job are not claimed without actual execution.
- Review source, tests, plans, security and commit history independently,
  then push only the exact reviewed warehouse SHA. Do not request a second
  queue slot while the Java edge request is pending. Before the C++ graph PR,
  restack its duplicate VER/build-tool backlog row against the final main
  selector state and rerun a normal NN49-negative feature plan.

The finite selection table could be encoded in SAT, but the production
evaluator's path patterns and current repository closure are checked by
tests and full-tree plans here. No SAT solver, arbitrary-repository proof,
hosted CI, PR, or merge is claimed by local verification.
