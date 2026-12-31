# Shared build-tool contract step: direct inputs

Issue: #24435. Base: `main@6615560ea5ebeba3280e7dbd69e78c17622d7668`.
Source pins: `code/specs/data/ci-gates.json@8e8d6a347ed9eac8977355107926d1159d792c82`,
`code/scripts/tests/test_build_tool_conformance_ci_selection.py@03d732011f5205e1bb95e88fb4d547e102c47d3e`,
`.github/workflows/ci.yml@89d201535204f788bac70dba3d4a2f4b69f24881`.

## Contract and scope

The shared `contracts-build-tool-conformance` step runs Python contract,
schema, boundary, and corpus checks. It does not compile the OCaml or Go
build-tool ports. The package graph legitimately rebuilds those ports after
their dependencies change, but using affected build-tool packages to select
this shared Python step also selects it for an OCaml graph-only edit that
changes none of the step's direct inputs.

Replace only this gate's broad `go/programs/build-tool` and
`ocaml/programs/build-tool` affected-package clauses with direct path inputs
for `code/programs/go/build-tool/**` and
`code/programs/ocaml/build-tool/**`. Retain all existing shared contract
fixtures, schema, script, and test paths. Do not alter BUILD dependency
closure, the workflow job, or the Java/Kotlin/Dart optional port gates.
Registry/workflow self-change and explicit force controls must still select
the shared step under the normal planner. A direct Go or OCaml build-tool
source change and each representative shared input must also select it;
an OCaml graph-only source or shard change must not. Optional build-tool
ports stay false for the graph-only control.

## Verification boundaries

1. Execute the old registry negative with the same selector predicate as
   the corrected test: an affected OCaml build-tool package caused solely by
   an OCaml graph changed path selects the shared Python step. Verify the
   corrected registry rejects that case, while preserving direct Go/OCaml
   source and shared fixture/script positives. Check path near misses and
   optional port isolation.
2. Run focused selector unit tests, the full Go build-tool test suite, and
   validated normal planner controls for graph-only, direct Go/OCaml source,
   shared contract input, registry self-change, workflow self-change, and
   explicit force. Inspect every special-job and optional-port flag rather
   than inferring them from package closure. Keep claims tied to the exact
   source tree and selected controls.
3. Run full-tree source boundary, corpus, CI-S20, and repository policy gates
   where affected. Review the exact staged tree and its security scan
   independently. Then use the documented CI-S19 scan/private/trigger/PR
   guards, remote push, exact-head preflight, and a single formal request;
   the parent agent is the sole queue comment poster. Do not claim hosted
   CI before it runs.

## Local verification receipt

The fixed registry removes only the two affected-package clauses for the
conditional shared Python contract step, adds direct Go and OCaml build-tool
source globs, and leaves its shared input paths, workflow, and optional port
gates unchanged. The old registry selected the step for an OCaml graph-only
source or shard edit through package closure; the corrected registry rejects
both through the same selector predicate. Focused selector tests pass 9/9,
Ruff passes, and the normal graph-only plan still includes the affected OCaml
build-tool package while selecting only `ocaml-capability-gate` (plan SHA-256
`fbc8811d3b0666f600fc87bd90787a15c98c6d7c8f50167c1c40182b2afda6a3`).

Ancestor-valid normal plans on the fixed registry show a non-sentinel Go
build-tool source edit (`change_kinds.go`) selects the shared step with 4/33
special jobs and no Java/Kotlin/Dart optional port job (SHA-256
`4f6cdeac13dc95a4b7d7f70d37d1784f492d9b7ff25ddc3d9842d6631c5740d3`).
The OCaml direct source control selects the shared step and capability gate
with optional ports false (SHA-256 `a6dcb99a0460187ef42fae6a902e44fdd733976a83c4a2cf3be1cf96897836c5`).
The representative shared script and fixture controls select the step with
optional ports false (SHA-256 `5060fee226d657250d32bf6f92dfbffcbb04e05e296de5b18e4053ffe02e92fc`
and `9d689180791ffbc75552dc735a1e8414a9afd10740196d073a6f1815bfa72edf`).
Workflow and registry self-change controls, plus explicit force, select all
33 jobs as fail-closed machinery controls. A direct `main.go` edit also
selects all 33 because the evaluator lists it as machinery; it is not the
non-sentinel Go selector control.

The full-tree compiled planner, CI-S20, source-boundary check, and corpus
validator pass on the fixed registry source: CI-S20 reports no new violations
with inherited stale-baseline warnings; the corpus validator reports 210
cases and 328 validated files. Pairwise merges with the queued ADJ, NN49,
and optional-port selector heads are conflict-free and retain both selectors.
The corrected source tree merges cleanly with main `9d1a5d4a` without scoped
registry, test, workflow, CI-S19, or receipt overlap. The corpus-fix merge
tree is conflict-free in both orders (tree `ffd2befecb3e5ff274214a2684d5290de3815e21`).
On that synthetic corpus merge, all six focused comment-only corpus tests
pass (log SHA-256 `ec1c0785bdfd7cd8ac4dfb692abfbe7275dfe366223f9b7a39a846c411087d0d`),
and the separate corpus validator reports 210 cases and 328 validated files.
Official Go 1.26.1 `go test ./...` passes all 21 package lines on corrected
source temp `adce5dfa5a4745091e120c94ffdc589e0814d6ce` (log SHA-256
`b149c0c47e0880fe1c4de94346644dfd490854f1ba1fc1509784c2317c53a678`).
The earlier full Go run failed only because `pwsh` was absent; this passing
run used a task-owned PowerShell 7.7.1 archive verified against its official
SHA-256 manifest. At that stage, final current-main gates, CI-S19, remote
preflight, hosted CI, and release queue handoff remained pending. No SAT proof is
claimed for the selector.

## Current-main release addendum

The independently reviewed source commit is `7b8a48e6b25b6f76f00e67866eda9bb61bcff95f`
(tree `a9f18451cee58a17f9e54acd29e20f0ff25d8ab3`). A conflict-free
merge of main `93f9c13cabd66738db85707ae8a2428e0b1cad52` produced
`b93e21af0085837ec8f4f9e788aaa5490d634d51` (tree
`24f53a6150d179c03554eb715466744f6e757666`). Main's intervening
papers, Rust matrix, and queue-lesson changes do not alter the reviewed
registry, selector test, workflow, CI-S19, or this receipt. Those blobs are
byte-identical across the feature and merge commits. The source-bound full
Go result above therefore applies to the merged source.

On the exact merged tree, CI-S20 reports no new violations (log SHA-256
`bd2cf611ec1d6b137f89a515aa7b987f37aeceaec0f9c905b6578ce78ce26955`),
the focused selector suite passes 9/9 (log SHA-256
`d137c8be3ffe1381a1661848d19be04dffac7d6ec8dff7739d4c2d4e292e02b7`),
the source boundary is in sync (log SHA-256
`7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`),
and the corpus validator passes 210 cases/328 files (log SHA-256
`bd4534c6d6cea990ca4c14baa80021b6b582b7725ed21d9ecd94bab44706a979`).
The validated current-main normal plan SHA-256
`7e7fd715aba526f61ce2e4e3a6026160a05d20e41330e1e294e8ea9492c26f2a`
reports zero affected packages and all 33 special jobs true because this
branch changes the registry itself; that is the expected fail-closed
self-change control, not an OCaml graph-only plan. CI-S19 exact-head scan,
remote preflight, hosted CI, and queue handoff remain pending.
