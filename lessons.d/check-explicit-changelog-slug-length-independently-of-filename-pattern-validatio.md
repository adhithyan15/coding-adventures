---
category: Repo policy / workflow reminders
---

# Check explicit changelog slug length independently of filename pattern validation

The D21k draft used a 65-character changelog slug despite the task's explicit
60-character budget. Pattern/document validation passed because its accepted
filename shape does not enforce that separate bound. A direct length check
caught the mismatch before review or delivery; the shard was normally renamed
to a shorter descriptive slug with the exact heading digest preserved.

Check all explicit budgets as well as the repository validator. A successful
pattern check establishes the accepted shape, not every task-specific limit.
Do not rewrite commits or change valid content merely to disguise the draft.
