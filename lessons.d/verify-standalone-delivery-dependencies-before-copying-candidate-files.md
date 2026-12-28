---
category: Repo policy / workflow reminders
---

# Verify standalone delivery dependencies before copying candidate files

A raw ELF section-inventory shelf assumed its passive ELF byte reader was on
main because an earlier loader-journal delivery had merged. They are distinct
contracts. Preparation committed a spec and copied candidate files before its
late dependency assertion discovered the absent module; a dependent test was
then started without branching on the collected preparation failure and failed
at import.

Resolve every production import and test helper against the exact target base
before writing specs or copying code. Check blob identities for existing
dependencies; log and deliver missing prerequisites separately. Collect a
preparation command's completion and inspect its exit code before starting
dependent work. A returned tool result is not necessarily success.

Preserve partial local work as an explicitly blocked shelf and record the failed
validation. Correct its availability claims; never relabel a missing dependency
as a passing standalone check or silently expand a bounded PR to include it.
