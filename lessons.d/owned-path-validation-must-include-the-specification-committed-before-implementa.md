---
category: Testing & coverage
---

# Owned-path validation must include the specification committed before implementation

A loader-journal test repair correctly committed its specification first. Its
later path guard compared the entire base-to-working-tree delta against only
the three implementation paths, so the committed specification triggered an
assertion failure before registry execution. This was a faulty validation
premise, not a production or test failure; no registry result was claimed.

List the complete owned delta, including the precommitted specification and
new changelog/lesson files. Include untracked files in that ownership check;
then rerun the previously blocked downstream checks. Keep the production-path
exclusion and exact allowance-subtraction assertions intact.
