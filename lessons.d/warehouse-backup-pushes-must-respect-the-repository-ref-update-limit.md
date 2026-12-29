---
category: Repo policy / workflow reminders
---

# Warehouse backup pushes must respect the repository ref-update limit

A warehouse backup attempted to create the delivery branch and two permanent
archive branches in one push. GitHub rejected all three updates with GH013:
"Pushes can not update more than 2 branches or tags." Nothing was published.

Check the actual remote state after rejection and retain the failed attempt.
Push one branch per invocation with `wpush` (CI-S19), never a bare multi-ref
`git push`. Every backup push still needs a passed /security-review of exactly
the commits it publishes, then the secret scan; a smaller compliant push is not
permission to force-update a ref or weaken another gate.
