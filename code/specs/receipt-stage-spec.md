# BLE CI receipt staging readiness

## Purpose and scope

The workflow adapter stages JSON receipts already emitted by the BVMS-58
controller. It does not invoke the controller and does not qualify physical
BLE behavior. This addendum defines how staged bytes become eligible for the
existing artifact upload step.

## Staging contract

For a selected controller job, the staging command must atomically claim a
fresh, job-private output directory. It must fail closed if the configured
path already exists, including an empty directory, or is a link, is not a
directory, or is not private to the current runner user. It must never copy
data into a directory that existed before the current command. The configured
parent is the runner's existing temporary directory; the command must not
create missing parents or follow a parent link.

The command may set `upload_ready=true` only after it has finished writing the
boundary and all available fresh-attempt receipts. Readiness means the staged
diagnostic bytes are complete and safe to upload; it does not mean the native
receipts passed qualification. A completed partial stage after a failed build
or a selected build's qualification failure is uploadable so reviewers can
inspect the failure. A malformed boundary, unsafe stage path, or interrupted
staging operation must not set readiness. The command must still return a
failure when selection is indeterminate, a successful build has the wrong
attempt count, or a receipt fails correlation, even though its completed safe
diagnostic stage is ready for upload.

The workflow upload step must depend on both `always()` and the stage step's
`upload_ready` output. It must continue to use the existing pinned upload
action, existing artifact name, and existing retention period. A valid
no-match job creates no stage and requests no artifact upload.

## Required tests

Tests must prove exclusive creation, private directory permissions,
preexisting-file and symlink refusal, and absence of an upload-ready output
for malformed or failed staging. They must prove that a complete failure
partial stage becomes uploadable, a successful qualified stage becomes
uploadable, and an unselected job neither creates output nor becomes
uploadable. Workflow contract tests must assert the output-gated upload while
preserving the pinned action and artifact name.
