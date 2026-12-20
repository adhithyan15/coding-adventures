---
category: Repo policy / workflow reminders
---

# Preservation pushes must respect the repository ref update limit

A warehouse update and three historical-head archives were sent in one push.
GitHub rejected every ref because repository rules permit at most two ref
updates per push. None of the intended remote preservation had occurred.

Read the actual rejection, split the same reviewed updates into pushes of at
most two refs, and collect each command's successful completion. Confirm the
remote values and fetch archived heads before deleting an owned checkout.
Do not report remote preservation from a started push or assume a multi-ref
push succeeded as a unit. Never change repository rules or force-update a ref
to resolve a batch-size rejection.
