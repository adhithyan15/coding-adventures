---
category: Repo policy / workflow reminders
---

# Resolve policy file paths from tracked files before source identity checks

A guarded main-integration proof guessed a generic dependency-allowlist path.
The repository uses an ecosystem-specific file, so object lookup failed
before the merge or any source mutation. That fail-closed result was useful,
but the guessed filename was unnecessary.

Read the policy script's declared defaults or enumerate the tracked policy
files before constructing identity checks. Assert that every selected path
exists on both revisions before mutating the worktree. Keep missing-input
preflight failures distinct from source-equality proofs and completed merges;
never silently omit the missing policy from the proof.
