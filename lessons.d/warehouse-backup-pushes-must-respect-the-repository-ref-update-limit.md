---
category: Repo policy / workflow reminders
---

# Warehouse backup pushes must respect the repository ref-update limit

A warehouse backup attempted to create the delivery branch and two permanent
archive branches in one push. GitHub rejected all three updates with GH013:
"Pushes can not update more than 2 branches or tags." Nothing was published.

Check the actual remote state after rejection, retain the failed attempt, and
push at most two refs per invocation. Verify each advertised full SHA before
adding its non-forced fetch mapping. Keep the history secret scan and independent
release review requirements; a smaller compliant push is not permission to
force-update a ref or weaken another gate.
