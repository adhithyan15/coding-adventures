# Direct-input build-tool conformance selector: bounded verification

Issue #24435. Reviewed spec-first `0cb1d7ceea27cdf11df87713571af9520c98ab01`
and source/lesson commit `3f168bba30ddfd8c77892c169efdd8cf3ad05af5`
(tree `c880f76959215dbfcab177830d4178f3be3873c9`) are based on
`main@c1929fc4d83ce06c3659d2fad00028ac75413497`. The latter was
independently reviewed and pushed to
`warehouse/contracts-build-tool-conformance-selector-main-24435`; its
remote head/tree/blobs/trailers were verified. The only registry change is
the shared Python contract step's path selection. Java, Kotlin, and Dart
selectors, the workflow commands, and the Go repository builder are unchanged.

## Executed local checks

- The Python selector test passed 9/9. It derives the ten invoked test files
  from the workflow and follows their local `build_tool_*` imports, then
  requires every input to match the gate. The Go `internal/cigates` package
  tests passed with 92.0% statement coverage, including real-evaluator
  graph-only negative, direct source/fixture/schema/boundary positives,
  removal/rename path identity, near-path negative, and force/unknown/
  registry/workflow fail-open controls. The Go 1.26.1 builder compiled from
  source. These focused tests are selection controls, not a proof of every
  future source import.
- The full-history, non-shallow Go builder discovered 6,547 packages in each
  validated normal plan. A disposable graph-only commit
  `bc09dda2efbd1c9c758f34527410cf5f75b604f3` (tree
  `ca4b146422c306a1e02eb0a4ce57ee09f20bbd2c`)
  changed an actual OCaml Graph source file relative to the reviewed selector
  head. Its plan SHA-256 is
  `5336db21d480193e4676ebba059dec035a7b742b337683e3adfae535fe26878b`:
  four affected packages include `ocaml/programs/build-tool` with its real
  BUILD commands, while `contracts-build-tool-conformance` and all optional
  Java/Kotlin/Dart build-tool jobs are false. Only `ocaml-capability-gate` is
  true among special jobs.
- A disposable direct OCaml build-tool source commit
  `f2086ceb75656470166421dd48f2680699723c98` (tree
  `0aa2d4c38cba62342590fcef13c7af8b23fddd21`)
  yielded three affected packages and selected the shared contract step,
  with the optional Java/Kotlin/Dart jobs false. Plan SHA-256:
  `05c44c1ffa4779e8437c6e826440f9eb791b18aa718a0201b3ebdcb51bde062d`.
  A disposable direct Go builder source commit
  `b0f29f4fbc083156358312e93e83f3045c205f94` (tree
  `20b42d88650aefc86e38d5da6c99f8336a92acc6`)
  also selected the shared step. Its existing gating-machinery fail-open rule
  intentionally selected all special jobs, including optional ports; plan
  SHA-256 `44b5dcafd6fed5966755a7a8128648717ebb14bd7aa3375b019edf8760c6650e`.
  The feature branch's registry self-change likewise selected all jobs by
  policy, with 16 affected packages; its plan SHA-256 is
  `7bb289d38914018bda2be55b6814981dc473f130e40dcf7b44d0dbdb83cd0288`.
  These plans report selection, not execution of their BUILD commands or CI
  jobs; none of the disposable commits was published.
- Workflow Python modules: schema 29/29, runner 107/107 after exact tracked
  source-boundary inputs were materialized, boundary sync 45/45, execution
  schema 33/33, execution runner 8/8, authority 16/16, Linux OCI 14/14,
  selector 9/9. Backend loader passed 17/17 under system Python 3.13 after
  the Codex runtime Python lacked Linux `fcntl.F_SEAL_*` constants. The
  conformance corpus validator reported 210 valid cases/328 files and zero
  conformance executions; execution-contract validation and
  `sync-boundary --check` passed.

## Open release gates

- The capability-broker module passed 34/35 on system Python; its kernel
  exec-sandbox case returned status 125 inside this container. The full
  workflow Python step is therefore **not** claimed green. Rerun that case
  on a host with the required Linux sandbox facilities or observe hosted CI.
- CI-S20's exact Git-tree check for the feature head fetched missing blobs
  through the blobless clone for over five minutes without a verdict, so it
  was stopped. The full doc-shard suite was not run on a complete language
  corpus checkout. Neither is claimed passed here. A broader `go test ./...`
  with coverage was also stopped after three minutes of a CPU-bound root
  package test without a result; the completed `internal/cigates` suite and
  its 92.0% coverage are the Go test claim above.
- The validated feature plan's registry self-change selects all gated jobs;
  those selected jobs, native Windows, and hosted CI have not run locally.
  This branch is warehoused, with no PR or formal queue request until the
  remaining exact-source gates and fresh final-head review/preflight are
  resolved. This local evidence is bounded scheduling behavior, not proof
  that a future dependency or workflow edit cannot introduce a new input.
