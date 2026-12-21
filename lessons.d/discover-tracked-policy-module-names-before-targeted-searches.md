---
category: Repo policy / workflow reminders
---

# Discover tracked policy module names before targeted searches

A targeted search guessed `monkey_patching*` and `test_monkey*` names from the
policy's display label. The actual source is `monkey_patch_policy.py`; the
search exited 2 for nonexistent operands and printed unrelated broad matches.
No dependent edit or validation used that unsuccessful search.

List paths first with `rg --files` in the intended current worktree, then pass
observed exact paths to the content search. A stale main checkout may also
lack lessons present in a reviewed shelf, so read those explicitly from the
correct commit rather than treating absent optional paths as confirmation.
