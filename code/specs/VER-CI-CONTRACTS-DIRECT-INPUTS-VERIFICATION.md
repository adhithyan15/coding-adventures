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
