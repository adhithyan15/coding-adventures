# NN49 direct-input selector verification

## Exact source boundary

This main-rooted branch starts at
`main@05ca9ed6e0a076f39f086bc29c05bd34a4bc1eda`. The P1 backlog row
and [specification](VER-CI-NN49-DIRECT-INPUTS.md) preceded implementation.
The current registry source was `ci-gates.json@8e8d6a34`. The historical
reviewed `f9f3be28` fix supplied the NN49 behavior; only its 16-entry
`packages` clause was removed from the current registry, retaining every
direct path and all other gate definitions. The current `cigates_test.go`
context was edited narrowly; `neural_framework_test.go` became the exact
historical reviewed result blob `4f4ec341`. No C++ graph source, BUILD recipe,
or build-tool prerequisite resolver changed.

The distinction matters because `cpp/graph/BUILD` names `c/iso-harness` as
a prerequisite. The build-tool planner must continue scheduling that
prerequisite, while an unrelated graph source or BUILD path must not select
the optional six-language NN49 job. Direct neural, matrix, C harness,
fixture, validator, workflow, and registry paths still select it, and
force/unknown-diff mode remains conservative.

## Bounded verification

Current-context unit tests use the production gate evaluator for graph
source/BUILD negatives against an affected map containing `cpp/graph` and
`c/iso-harness`, plus direct harness/matrix/neural/fixture positives. The
existing NN49 table covers additional direct native/script/workflow paths,
near-miss negatives, affected-only negatives, and force. The one path-only
exception in the general job-gate invariant is scoped to NN49. A replay
of the old registry against the same graph-only control is required to
demonstrate that the negative would fail before this fix.

The sparse task checkout's first full `internal/cigates` run was not a valid
repository-wide result: `TestKilnActionKeyUsesExistingGoDependencyClosure`
failed because the sparse checkout omitted unrelated Kiln package inputs.
Focused NN49 and registry tests on Go 1.26.1 passed. On the complete-tree
simulation `1afd40b6` (tree `66aab4f6`; source/test/selector/lesson blobs
match the staged tree),
the full `internal/cigates` suite passed. The old registry's exact graph
source/BUILD negative failed as intended (log SHA-256 `9554521b`), whereas
the new selector passed. A first `go test ./...` run was limited by missing
PowerShell Core in the task environment, not a source failure. The task-local
PowerShell 7.4.7 archive matched the upstream release SHA-256
`CFD57927B7A0D9F2DA400471EA8DADC3CEB52F5E4A4A9A51C20495B4071F055A`;
the complete-suite rerun passed all 21 Go packages (log SHA-256
`6f4950e2`). Complete-tree `go vet ./...` passed (empty log SHA-256
`e3b0c442`).

Normal validated plans used complete-tree synthetic commits, never a sparse
diff or a hand-constructed gate call. A graph-header plus graph-BUILD-only
diff from selector simulation `1afd40b6` selected two affected packages,
`cpp/graph` and prerequisite `c/iso-harness`, while all 33 special jobs,
including NN49, remained false (log/JSON SHA-256
`0b5f9a75`/`c895f6c9`). Direct Python neural source, Python matrix source,
and `c/iso-harness/lib/iso-lib.sh` each selected NN49 alone among special
jobs, with 10, 20, and 352 affected packages respectively (log/JSON SHA-256
`942c12f8`/`40d0119a`, `b91c9461`/`d8f218a7`, and
`711d9e84`/`2ff2d578`). A whitespace-only, valid JSON fixture diff selected
NN49 alone with zero affected packages (`67c189e6`/`2eb1a77d`). Force,
validator and workflow positives were checked by production-evaluator unit
tests, not separate normal plans. The registry-self-change plan against actual
`main@05ca9ed6` selected all 33 special jobs once, with 78 affected
packages (`d9b03134`/`8faf5b3f`). Each plan discovered 6,538 packages and
reported orphan checks OK. A combined plan against `main@b076f433`
selected all 33 special jobs, with 78 affected packages
(`014447cd`/`03c4d471`). The refreshed normal plan against
`main@7270bbc1` also selected all 33 with 78 affected packages and orphan
checks OK (log/JSON SHA-256 `7f2d5177`/`0bb92299`).
Main drift to `b076f433` was unrelated Rust CI-S16 work, and drift to
`7270bbc1` touched only Ruby chief-of-staff channel activation. Both
`git merge-tree --write-tree` checks were clean (`897e7056` and
`54eb6806`), but the branch has not been restacked or merged. Affected
counts and plan flags are planning evidence, not executed BUILD or hosted CI
runs.

Global compiled doc-shard `--check` passed (empty log SHA-256 `e3b0c442`).
CI-S20 had no new violation, retaining pre-existing Rust baseline warnings
(log SHA-256 `85bcaf02`); boundary and corpus checks passed (log SHA-256
`7f18a34b`/`7f97a48e`).

The [lesson](../../lessons.d/optional-ci-jobs-need-direct-inputs-when-build-prerequisites-are-shared.md)
records the selector distinction. `lessons.py validate` reported 3,445
shards with zero problems (log SHA-256 `0ffb7e48`). A finite SAT encoding of
the gate truth table is feasible, but no solver or general proof is claimed.
No NN49 native six-language job or Windows recipe was executed locally unless
a later log names that execution.

Independent correctness/security review passed at exact staged tree
`22ddf06138ded9de42650124dc7d4f3590c6ee5a`. CI-S19 exact-history
security checks and independent remote verification passed for implementation
`warehouse/neural-conformance-direct-inputs-main@e8fd4c4432ce695942adc4363b4e64ada2d3087a`.
Read-only CI-S19 preflight on that head passed (log SHA-256 `7661f425`), but
current-main restack, the Java queue, hosted CI, PR, and merge remain pending.
The separate receipt/backlog/cross-link status update was checked in complete
disposable metadata simulation `d049a7c7` on the exact implementation parent
`e8fd4c44` (sim tree `cca3a67e`). Its normal validated docs-only plan
discovered 6,538 packages, changed zero packages, selected 62 affected
products/unknown inputs, passed orphan checks, and selected zero of 33 special
jobs, including NN49 (log/JSON SHA-256 `13a42aad`/`c00e5ae0`). The final
metadata tree differs from this simulation only in this plan account.
Independent metadata review passed at exact staged tree
`22b4baa4ba43f660284e8725efe3250d59441194`; final remote metadata
verification remains pending.
This is a selector-only branch; the C++ cycle release needs a later restack that
deduplicates the already logged `VER-CI-NN49-DIRECT-INPUTS` row. The Java edge
one-PR queue remains separate.
