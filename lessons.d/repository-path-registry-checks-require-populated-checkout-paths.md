---
category: Repo policy / workflow reminders
---

# Repository path registry checks require populated checkout paths

The bounded MIR receiver extraction used a sparse worktree with only script,
spec and two sample package cones. Its21-test CI registry suite checks that
every declared package/path actually exists, so299subtest failures reported
omitted checkout paths despite all74related VER35 tests passing. Populate the
required tracked paths (or disable sparse checkout for that worktree), then
rerun the unchanged guard. Never replace missing inputs with empty directory
stubs, skip the guard or describe an incomplete sparse run as passed.

Wait for checkout/index operations to finish before dependent validation or
Git mutations, and capture verbose registry failures in a local log with a
short summary. Check the actual extracted diff and new-file whitespace, not
only the earlier warehouse review.
