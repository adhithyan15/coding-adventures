---
category: Repo policy / workflow reminders
---

# Run full new-file whitespace checks when extracting previously reviewed code

The isolated inventory extraction copied previously reviewed source from the
warehouse. Its first staged whitespace check found an extra blank line at EOF
that incremental later warehouse diffs did not touch. Normalize that ending
and run the staged/full new-file diff check before committing or pushing.
Prior review of an incremental branch does not replace validation of the
actual extracted PR diff. Core behavior and CLI/test bytes otherwise matched.
