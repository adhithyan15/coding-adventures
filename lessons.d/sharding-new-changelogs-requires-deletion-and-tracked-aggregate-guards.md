---
category: CI & GitHub Actions
---

# Sharding new changelogs requires deletion and tracked aggregate guards

A new DOC_SHARD_PLANS entry is not protected merely because `--check` passes.
The books workflow must also name its shard glob in the deletion guard and its
aggregate path in the trackedness gate. Keep every continued shell argument
inside that invocation; a missing backslash can silently remove later paths.

Validate the whole current plan table against both lists, including the
mutable-plan exclusions and whole-entry matching controls. Preserve the
existing failures as regression evidence and add protection rather than
weakening the assertions or enabling aggregate tracking. Run focused static
checks and the complete current documentation check before a normal PR push.
