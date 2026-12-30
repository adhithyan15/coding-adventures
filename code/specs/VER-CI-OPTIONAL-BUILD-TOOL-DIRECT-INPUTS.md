# Optional build-tool conformance direct inputs

Status: spec-first for `VER-CI-OPTIONAL-BUILD-TOOL-DIRECT-INPUTS` on
`warehouse/optional-build-tool-direct-inputs-current-main`, rooted at
`main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`.

## Source boundary

Current main has `code/specs/data/ci-gates.json` blob `8e8d6a34` and
`code/programs/go/build-tool/internal/cigates/cigates_test.go` blob
`eb68784f`. The historical reviewed candidate
`warehouse/optional-build-tool-gates-main@672ebd9760e71a243b7311ac0d14b1dbbf498623`
has parent `6921e6017f0286f4c586b0ccbb96105e22ff87c2`; its registry/test
context differs from current main. Transplant only the three optional
conformance selector changes and their regression semantics. Keep current
main's other registry entries, evaluator, BUILD scheduler and test changes.

## Contract

The Java, Kotlin and Dart build-tool conformance *steps* select when their
respective direct port source path changes. Their `paths` clauses remain
unchanged. Remove only their `packages` clauses, which currently select the
steps when the port package enters the transitive affected closure through a
shared source-input boundary. A shared fixture or runner can still select the
required neutral Go build-tool conformance step according to its own gate.
Neither shared boundary regeneration nor a Java graph-only edit may select
the optional steps without a direct port input. The affected package closure
and prerequisite-closed BUILD scheduling remain unchanged. Keep force and
registry self-change behavior, including all 33 special gates on a registry
self-change. No optional conformance step or direct port source loses its
positive selection.

## Verification

Use the production Go gate evaluator in unit tests for affected-closure
negative and direct Java, Kotlin and Dart positives. Include an executed
historical-clause control if feasible: restoring the three old package
clauses in a copied registry must reproduce the false positive under the
same evaluation predicate. Run full Go build-tool/cigates tests and vet;
provide task-owned checksum-pinned PowerShell Core for the full Go suite if
the normal environment lacks `pwsh`, or bound any remaining limitation.

On a complete nonshallow tree, run normal validated plans for a Java
graph-only change (optional steps false while its BUILD remains scheduled),
one direct source input for each of Java, Kotlin and Dart (corresponding
optional step true), and a registry self-change (all 33 special steps true).
Inspect the exact plan JSON flags, affected counts, orphan check and any
fallback warning. Document planner selection separately from executed BUILD.
Run docs/lesson checks as applicable, scoped/global doc-shard checks,
CI-S20, boundary and human-language corpus guards. Review exact staged
trees, CI-S19 history/credential scan, private/trigger/open-PR preflight,
then independently fetch any warehouse upload. The result is warehouse-only
until a separate release decision; no hosted CI, PR or merge is claimed.
