# VER35x — Quarantined crates publisher before credential access

Work item #21228 under P0 #21183, following VER35w. The existing job packages
tagged source with Cargo while publishing identity is available. Remove that
path now rather than treating source configuration scans or a post-upload hash
comparison as authorization. This quarantine does not implement a live sender.

Keep publish-crates job identity, release/Rust trigger and dependencies on
parse-tag/verify-tag/judge/attest. Give the job contents read only, with no
release environment or id-token permission. Remove Rust setup, candidate
checkout, Cargo/configuration scan/packaging/publishing, registry probes,
crates auth action, token environment and post-upload fetch. No manual Cargo
first-version fallback or unqualified publication option remains in this lane.
Other registry jobs and mandatory floor/attestation guards are unchanged.

The job checks out the protected main tool tree explicitly, with credentials
not persisted, full raw objects and no submodules/LFS. Candidate source stays
raw Git objects; never check it out or execute it. Supply expected source from
GitHub's commit context and package/version/artifact filename from validated
upstream outputs through env fields, never expression interpolation in shell.

Fetch the expected candidate object only after validating a lowercase40hex
revision and canonical owner/repository slug. Use a fixed public GitHub HTTPS
URL, fixed system Git, cleared environment with system/global configuration and
prompts disabled, no replacement objects/hooks/fsmonitor/file/ext protocols or
submodule recursion. Trusted checkout metadata and Git/runner integrity remain
preconditions; this is not a newly authenticated tool receipt. No publishing
credential or OIDC capability is granted while processing those objects.

Download only the judged artifact. Invoke trusted-main ver35_crate_upload.py
with isolated Python and exact expected context/explicit raw Git database.
Retain metadata-only preparation diagnostics in a runner temporary file; never
send prepared bytes. Immediately afterward an unconditional, non-skippable,
non-continue-on-error shell step emits a fixed unavailable-authorization error
and exits1. Preparation success is not authorization; unsupported/missing
preparation data already fails earlier. The job never asks the owner to approve
an environment deployment just to discover that the sender is unavailable.

Tests inspect the actual supported literal workflow layout with closed job/step
boundaries, main tool/source wiring, exact read-only permissions and absence
of environment/OIDC/auth/Cargo/upload paths. Harmless mutation controls must
detect wrong ref/permission/command/source context or skipped refusal. Execute
the actual constant refusal script locally with harmless prepared-data marker
files and verify nonzero status. This is a workflow regression contract, not a
general YAML/shell proof. Keep all isolated-Python/no-expression controls and
real F13/attestation refusal tests. Independent security review before push.

Future enablement is a separate reviewed change: a trusted isolated sender must
independently verify complete source/evidence/policy/artifact-bound hardware
approval, transfer exact immutable prepared bytes, contain credentials and
qualify origin/redirect/response/retry semantics. Old/untrusted tagged workflow
versions and external publisher/ruleset/account settings remain separate trust
boundaries; this source change cannot secure them retroactively. No registry,
account, key/enrollment or approval operation occurs here. F13 unavailable.
