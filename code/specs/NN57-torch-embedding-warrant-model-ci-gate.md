# NN57: CI gate for the bounded Torch embedding Warrant model

## Purpose

NN54 defines a small integer projection model for one Torch embedding Warrant.
This gate runs its committed validator when a pull request changes an input the
validator consumes. It checks the model contract only; it does not prove that
the Python package implements the model, type-check Python, run SAT or fuzz
analysis, or validate floating-point and tensor behavior.

## Selection contract

The required job gate is named `torch-embedding-warrant-model`. Its selector
includes the `typescript/warrant-compiler` package and these explicit inputs:
`code/specs/NN54-torch-embedding-bounded-warrant.md`,
`code/specs/NN57-torch-embedding-warrant-model-ci-gate.md`,
`code/specs/ct-compare.warrant`,
`code/specs/fixtures/warrant-syntax-v1/cases.json`,
`code/packages/typescript/tsconfig.base.json`,
`code/scripts/validate_torch_embedding_warrant.mjs`,
`code/scripts/tests/test_torch_embedding_warrant_ci_gate.py`,
`code/scripts/tests/test_ci_metadata_consumer_split.py`,
`code/programs/go/build-tool/internal/cigates/torch_embedding_warrant_test.go`,
`code/specs/data/ci-gates.json`, and `.github/workflows/ci.yml`. It includes valid
`*.warrant` model files under the Torch package, including additions, deletions,
and rename destinations. It excludes draft or backup suffixes, unrelated
documentation, sibling compiler packages, and ordinary Torch Python source
files. A forced main-branch run selects the gate.

The selector regression tests cover package and path selection, deletion and
rename behavior, forced-main selection, and the negative cases above. The
selector remains part of the existing CI detect and plan-completeness contract.

## Execution and verdict

One Node-capable job in the existing `ci.yml` workflow installs the declared
Warrant compiler package dependencies, builds it, runs its package tests, and
executes `code/scripts/validate_torch_embedding_warrant.mjs`. The job is
selected only when the gate output is true. It uses the repository's pinned
Node version and existing action convention; it does not add Node to a Python
BUILD dependency or create a separate PR workflow.

The always-running `ci-gate` roll-up owns the verdict. When selected, only a
successful job passes; failure, cancellation, skip, missing or unknown result,
pending result, and malformed selector state fail closed. When unselected,
skipped or successful is acceptable, while unexpected failure remains a
failure. Existing exact-head, complete-plan, and always-run behavior is
preserved.

The named `Validate Torch embedding Warrant model` step must occur exactly
once, run unconditionally from the repository root, and contain only the plain
`node code/scripts/validate_torch_embedding_warrant.mjs` command. Step-level
conditions, error suppression, alternate directories and shell suffixes are
outside this bounded accepted profile. Execute its actual shell with a child
returning 17; that failure must propagate. The existing shared job may contain
other model steps using the same current-job compiler; do not restrict its
total command count or introduce dependencies on unpublished model lanes.

The already required, independently registered metadata-consumer checker must
require the exact Torch guard discovery command in the unconditional metadata
step. Require its plain, unique invocation, no conditional/error-suppressing
metadata header, and no shell control-flow wrapper around the catalogue.
Regression controls remove/mask the invocation and skip/mask the payload;
retain their actual acceptance failures before repairing the guards. These
stdlib text-profile checks are not a general YAML or arbitrary-shell proof.

## Regression scope

Go selector tests exercise the production registry and detect implementation.
Python wiring tests pin the registry, detect output, one job, and roll-up
dependency, then execute the actual roll-up shell for selected, unselected,
and malformed-result cases. This gate is only model-conformance evidence and
must not be described as source equivalence or implementation proof.

## NN61 compatible batching

NN61 extends this stable gate/job/output with the separate NN58 profile. One
compiler build/test executes Torch validation, NN58 admission tests and NN58
validation. Either profile input selects the whole job; no model may skip.
NN61 lists the added exact consumed paths and bounded evidence.
