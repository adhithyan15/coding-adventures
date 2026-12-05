# KILN05 — Required sandbox workflow boundary

This specification covers moving the required Kiln sandbox job body out of the
shared CI workflow so later sandbox-only edits can select only the Kiln gate.
It does not alter which tests are required, their assertions, or when scheduled
and manually dispatched stress runs execute.

## Contract

- `.github/workflows/ci.yml` remains the sole caller of the required job. Its
  job ID remains `kiln-sandbox`; it retains `needs: detect`, the registry-backed
  `if`, and the two-image Ubuntu matrix. `ci-gate` continues to depend on that
  same job and consume its aggregate result.
- The caller invokes `.github/workflows/kiln-sandbox.yml` as a local reusable
  workflow. The reusable workflow declares `workflow_call` inputs for the
  selected runner OS and the sparse-checkout pattern. The caller passes both
  explicitly and forwards the dispatch `full_build` boolean so scheduled and
  forced-manual stress conditions keep their original behavior. The callee owns
  the job's runner, 30-minute timeout, read-only contents permission, and
  checkout and test steps.
- The reusable workflow preserves the existing pinned actions, checkout
  options, test commands and environment, output assertion, and sandbox
  assertion-script coverage byte-for-byte in behavior. Stress steps moved by
  PR #20389 remain conditional on schedule or a full manual dispatch and retain
  every repeat count and failure report.
- The `kiln-sandbox` entry in `code/specs/data/ci-gates.json` includes the exact
  reusable-workflow path. An edit to that path alone selects the Kiln gate;
  unrelated package gates remain unselected. The shared `ci.yml` and gate
  registry remain global gate sentinels, so the one-time extraction change
  still runs all gates.
- Always-run metadata contracts continue checking workflow wiring, registry
  validity, and toolchain pins. Tests pin the caller/callee interface and
  prove that the called workflow path selects Kiln but does not fan out to
  unrelated registered gates. Invalid or missing local workflow references,
  missing required inputs, or a caller/callee contract mismatch fail closed.

## Validation boundary

The sandbox gate remains required and runs once on each matrix image for
ordinary pull requests. The existing one-pass sandbox suite and its parser,
capability, and output assertions remain on that critical path. Repeated
stress runs remain scheduled/manual as specified by PR #20389. This extraction
is a wiring change, not permission to weaken that coverage or broaden future
sandbox-only edits to all gates.

The first extraction PR changes `ci.yml` and the gate registry, so existing
global workflow-change behavior still selects every gate once. The narrower
selection applies after that version lands, when a later change touches only
`.github/workflows/kiln-sandbox.yml`.

## Generic Linux Go build prerequisites

The ordinary `build` matrix also runs Kiln's actual native build/check fixture
through its package BUILD. Before any selected Go package tests, its ephemeral
Linux runner must have the same unprivileged-user-namespace prerequisite as the
dedicated sandbox lanes. Immediately after Go setup, a step guarded by both
`runner.os == 'Linux'` and `needs.detect.outputs.needs_go == 'true'` sets
`kernel.apparmor_restrict_unprivileged_userns=0` when that kernel knob exists.
A failed update fails the step; it must not be suppressed. A kernel without
that AppArmor knob needs no corresponding update.

The Go selection condition also covers dependency-triggered Kiln builds and
forced full builds; it must not depend only on an edit to Kiln's own paths.
The common matrix setup precedes ordinary PR, PR-shard and scheduled/full
package execution. The independently conditioned Forme setup remains intact.

This is hosted-runner preparation, with a host-wide effect for the remainder
of that selected ephemeral Linux job. It does not change sandbox policy,
spawn/refusal classification, positive terminal acknowledgement, residue
preservation, cleanup, test assertions or required gates. Both dedicated
Ubuntu sandbox lanes retain strict non-skipped native fixture validation.
Workflow checks must reject a missing prerequisite, a weakened platform/Go
condition, suppressed setup errors, or placement after package execution.
