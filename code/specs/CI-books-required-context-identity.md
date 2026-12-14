# CI — Restore the runner-backed Books required context

#21402 is a P0 repair after the attempted no-op optimization #21370. Commit
this contract before workflow/test changes. This work reuses an existing owned
full checkout temporarily; the separate VER35 warehouse branch and local bundle
preserve paused work. No registry, signing, account or provider operation.

## Native failure and fallback

On pull-request #21394 head d87cebd6aaf31089008ee1fb58322fab504dac35,
[Books run49127809148](https://github.com/adhithyan15/coding-adventures/actions/runs/49127809148)
completed successfully. Detector and canonical-output validator succeeded;
selected workers legitimately skipped. Skipped check/job151140557203 was named
literally `github.event_name == 'pull_request' && 'Human Languages Books gate' || 'Human Languages Books push gate'`.
The exact `Human Languages Books gate` context was absent from current-head
check-runs. CI was also queued; absence is not claimed as the sole pending
condition. Workflow success is not required-context identity or merge evidence.

Follow the already specified fallback in
[the attempted optimization contract](CI-books-noop-required-gate.md): restore
the previous runner-backed gate. Do not change required names/rules to accept
the literal expression, publish a synthetic check, rename contexts globally,
cancel/rerun unchanged old runs, or infer that every skipped dynamic job name
behaves this way. This native observation disqualifies this attempted shortcut.

## Minimal implementation

For existing job `books-gate`, replace only its no-op allocation predicate with
`if: always()`. Include a short comment identifying required-name evaluation as
the reason. Preserve its exact event-specific `name` expression, runner
`ubuntu-latest` and dependencies `[detect, build, bash_compat, windows_shard_boundary]`.
An unrelated change reaches the real shell verifier on a runner and passes
only its original canonical false/skipped/skipped/skipped tuple.

Keep canonical producer/job-output bindings and mandatory producer validator,
the complete original shell tuple verifier with `id: verify` and `if: always()`,
all environment bindings/quoted expansions, and the final cancellation/missing
verification guard unchanged. No continue-on-error, omission fallback or
cancellation exception. Job allocation does not itself mean success; all bad
detector/output/worker/step outcomes still fail through the existing checks.
Preserve the documented race after final cancellation sampling and forced-loss
limitations; do not claim execution after a runner is unavailable or cancelled.

No other workflow changes: preserve triggers, sparse/path detection, selected
Ubuntu/macOS/Windows workloads, permissions, pins, caches, concurrency, token
handling, publication/preflight/release/Pages behavior and PR/push separation.
The allocation shortcut is the only behavior being rolled back. Do not remove
the hardening added alongside it or introduce a parallel check publisher.

Update the existing workflow-contract test to require `always()`; retain all
real extracted Bash validation/verifier/guard and selection tests. Remove only
the obsolete local finite model of the disabled skip predicate, whose truth
table cannot qualify GitHub scheduling or dynamic check-name evaluation. Its
uppercase-producer rejection remains covered by real validator tests. Do not
replace it with another test that merely copies the constant condition. Rename
the test class for the current required-gate contract. Document the native
limitation as a lesson. Mark the old optimization specification historical and
unqualified, with this contract authoritative for current behavior.

## Validation and rollout

Run the full affected Python publication/workflow suite with resource warnings
as errors, registry/workflow hygiene and relevant Bash/Windows source checks,
Ruff, full documentation shards, lessons and diff checks. Compare workflow
bytes outside the gate admission/comment block with the fresh main baseline;
preserved security/workload fields must be exact. Mandatory independent
read-only exact-head review precedes normal push, attached PR and protected
squash auto-merge. Keep #21402 open for the following native follow-up.

The workflow-edit PR selects Books work, so retain its actual current-head
required `CI gate` and `Human Languages Books gate` outcomes and actual merge
proof. It verifies a selected run, not the unrelated no-op case. After actual
merge, refresh affected PR heads, merge current main normally into those owned
branches, run relevant checks/review and push to trigger new-head checks. A
rerun of the unchanged old workflow cannot repair its job name. On an actual
unrelated PR require detector success/canonical false, selected workers skipped,
a runner-backed exact named Books gate with real verifier success, and existing
required-context acceptance. Observe the actual state/name/app on the exact
head; model or workflow success alone is insufficient. Missing/incomplete/fork/
main-push/cancellation qualification stays explicit; do not cancel live runs to
manufacture evidence. No protection or credential changes.
