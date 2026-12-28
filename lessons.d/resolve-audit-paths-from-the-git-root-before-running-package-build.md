---
category: Repo policy / workflow reminders
---

# Resolve audit paths from the Git root before running package BUILD

A restack audit used repository-relative paths while its shell was inside the
leaf package. The preliminary source-blob check succeeded, but the profile-file
snapshot failed on a doubled path. A following BUILD command still ran because
the shell sequence did not stop on that failure.

Resolve the audit root with `git rev-parse --show-toplevel`, and require a
successful audit before dependent validation starts. The corrected receipt
verified repository profile files against HEAD and frozen native/profile/export
files against their immutable reviewed manifest. No held profile was changed.
