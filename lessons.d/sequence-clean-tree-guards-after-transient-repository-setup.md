---
category: Testing & coverage
---

# Sequence clean-tree guards after transient repository setup

A metadata check may temporarily link its owned dependencies into a worktree.
A concurrent qualification launcher can then refuse its clean-tree guard before
any policy command runs. These operations have a dependency even when their
substantive checks are independent.

Finish the metadata check, remove only its identity-checked owned link, verify
the clean tree, and then launch qualification. Preserve a setup refusal with
its actual command and stage; do not describe it as a dependency-policy or
product failure, and do not weaken the clean-tree guard.
