---
category: Testing & coverage
---

# Qualification evidence paths need an explicit repository root

An evidence-binding snippet used repository-relative paths while its shell was
running the package BUILD directory. It failed to find the existing reference
manifest, before writing any artifact. The subsequent package commands ran,
but that did not make the failed binding step successful.

Resolve artifact paths from an explicit repository root and run compound check
commands fail-fast. Rebind exact final check logs only after their commands
complete, then verify every retained hash independently. A successful last shell
command must never stand in for an earlier failed evidence operation.
