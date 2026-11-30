# CI-S14: Run gated metadata consumers beside the full-tree contracts job

## Status

Implemented locally with the required Windows bootstrap baseline in
`ede2f68bbdbfda5ade97865c691fc7e0fe3d1b3e`; exact full-versus-projection parity
and hosted required-check validation remain pending. This specification
describes one bounded change to the required pull-request workflow. It does not
change the full-tree metadata contract inventory or promise that the whole
workflow is under ten minutes.

## Evidence and objective

The latest measured metadata-contract run spent 634 seconds processing in the
`Repo-wide metadata contracts` job; the detect job spent 98 seconds and the
required roll-up 3 seconds. The queue-free DAG critical-path estimate was 735
seconds. Within the metadata job, ADJ stdlib validation took 112 seconds and
build-tool conformance took 63 seconds. The historical runner timing is one
sample, not a stable latency guarantee. Keeping all original setup in the
metadata job leaves about 459 seconds there after moving those 175 seconds of
consumer steps. The new job is estimated at up to 290 seconds including its
own setup, yielding a predicted critical path of `98 + max(459, 290) + 3 =
560` seconds before runner queue time. This is a hypothesis to measure on
hosted CI, not a measured saving.

The existing metadata job must remain unconditional and full-tree/full-history:
it validates repository-wide invariants, human-language data, and current Git
index state. This change gives only its two expensive, independently selected
consumer steps a parallel required job. All assertions and commands remain
enabled under the same selectors.

## Gate selection inputs

The registry row `contracts-adj-stdlib` retains its current package and path
selectors, including broad `code/scripts/tests/**`. ADJ report discovery scans
all Python/Rust/JS/TS test text, so a test file can contain a reference even
when the changed test is unrelated by filename. Add the missing direct inputs
used by the ADJ report/provenance/manifest commands:

- `code/specs/data/adj-stdlib-provenance/**` (CAS objects, manifest, schema),
- `code/specs/data/adj-stdlib-coverage/**` (manifest and schema),
- `code/packages/rust/Cargo.toml` and `code/packages/rust/Cargo.lock` (the
  workspace and lock used by the `adj-lang-cli` builds), and
- root `.cargo/config.toml` (Cargo is invoked from repository root, so this
  configuration is in its working-directory ancestor search).

Keep broad test coverage. Do not replace it with filename-based or content-aware
test discovery. Add positive registry fixtures for each newly covered path
using an empty affected-package map, so direct-data changes still select ADJ.
Verify that Rust path-dependency reverse closure continues to select
`rust/adj-lang-cli` for changes in its transitive dependencies.

## Consumer job and checkout

Add one inline `consumer-validation` job in `.github/workflows/ci.yml`:

- it depends only on `detect`, runs on `ubuntu-latest`, and has read-only
  `contents` permission;
- it runs when either ADJ or build-tool conformance selector is exactly `true`;
- it uses the same selectors for the two moved steps and does not run either
  step when its selector is false;
- the original `contracts` job keeps its existing steps, SDK setup, command
  bodies, and selector conditions. In particular, retain Rust setup there for
  capability-cage consumers and retain the JDK/Gradle/Dart setup as currently
  wired until the moved consumers have been independently verified.

The new job uses a non-cone sparse checkout based on the existing lean path
selection. Add exactly these three singleton human-language files because the
conformance runner test directly reads them:

1. `code/learning/human-languages/core/grammar-slots.json`
2. `code/learning/human-languages/data/generate_grammar_cells.py`
3. `code/learning/human-languages/spanish/grammar-cells.json`

The projection check must compare real Git-selected paths against all concrete
repository-boundary inputs and those three explicit test reads. Confirm ordinary
non-corpus files and fonts remain present and a representative human-language
lesson remains excluded. Keep current-index semantics; no evidence found that
these consumers need historical blob lookup. Do not change global lean patterns,
full-tree metadata checkout, or introduce a persistent cache/artifact handoff.

Use the runner's existing `python3` for the moved bodies and install
`jsonschema==4.26.0`. Duplicate Go 1.26.1, Node 22.23.5, and uv 0.13.7 setup
unconditionally, as the original metadata job does. Disable persistent Go,
Node, and uv caches; Gradle may read but must not write its shared cache. Install
Rust 1.100.0 when ADJ or capability-cage is selected, preserving the original
Rust setup eligibility. Install Temurin 21, Gradle, and Dart 3.12.2 only for
build-tool conformance. Keep the original metadata job's setup and conditions
unchanged.

Move the existing ADJ step body and conformance step body without dropping,
reordering, or weakening commands or assertions. Keep ADJ cgroup create, trap,
test, report, restore, and remove operations in the same step and preserve the
three `/tmp/adj-stdlib-*.json` report paths. Give the moved steps stable IDs.
No extra cache writer or shared output is introduced.

## Required-rollup contract

The `ci-gate` job depends on `consumer-validation`. It requires that job to
succeed whenever either raw selector is true; it permits `skipped` only when
both selectors are exactly false. Missing or malformed selector values fail
closed. Existing forced-full, scheduled, dispatch, superseded-head, and
current-head cancellation behavior remains unchanged.

The workflow contract test checks required `ci-gate.needs` entries by
job-scoped membership, not list adjacency or order. Additional required jobs
may be inserted without weakening the required dependencies.

The consumer job ends with an `if: always()` verification step that checks each
raw selector against its actual moved step outcome. For each selector, only
`true:success` and `false:skipped` are valid. This prevents a selected step
removed or conditionally skipped by a workflow regression from producing a
green job. The required roll-up checks the job result as well as the raw
selectors.

Update the actual-shell `test_neural_framework_ci_gate.py` fixture harness and
all importers to seed the two selector values and consumer job result. Preserve
the superseded-workflow early exit. Exercise both selectors false; each
selector alone true; both true; and selected step/job skipped, failed,
cancelled, missing, or malformed states. The shell must reject every
selected-without-success and selector-shape error.

## Completion checks

1. Registry fixtures show each added ADJ direct input selects the step with an
   empty affected-package set; unchanged unrelated inputs do not broaden the
   selector. Rust dependency-closure fixtures still reach `adj-lang-cli`.
2. Workflow contract tests verify the new job's conditions, permissions,
   dependencies, checkout projection, SDK versions, IDs, and exact moved
   commands, while proving the original full-tree job retains all other
   commands and setup.
3. The full and projected checkout produce identical ADJ and conformance
   evidence on one fixed source tree: report JSON bytes/counts, each test's
   pass/skip inventory, and conformance corpus validation. Any local inability
   to run cgroup-dependent or SDK-dependent checks is recorded; hosted
   validation remains required.
4. The actual-shell required-gate tests cover selected/skipped/failure/malformed
   cases and preserve superseded-head semantics. Workflow/schema/registry tests,
   Go vet, pinned Ruff, lesson validation, and diff checks pass.
5. Hosted CI records queue time separately from processing time. Compare
   full-tree metadata job, consumer job, detect, gate, and queue durations. A
   537-second DAG estimate is a prediction only; extra runner startup and setup
   may reduce the realized saving.

## Boundaries and risks

This change does not narrow repository-wide metadata checks, replace broad test
triggers, alter ADJ selection semantics beyond the missing direct inputs, or
claim all CI will meet the ten-minute target. Sparse-checkout mistakes could
hide inputs or produce skips, so parity includes paths, report content, and
skip inventories. The extra required job consumes another runner; queue delay
is measured independently. If either consumer needs files beyond the specified
projection, expand only this job's explicit inputs and update parity tests
before relying on it.
