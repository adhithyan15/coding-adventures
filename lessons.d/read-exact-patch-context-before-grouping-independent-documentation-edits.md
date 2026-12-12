---
category: Repo policy / workflow reminders
---

# Read exact patch context before grouping independent documentation edits

A multi-file patch added new documentation alongside an update whose assumed
heading did not exist. Context verification rejected the patch, including the
independent additions. Read the current heading first, then use exact context
or separate unrelated additions. After any rejected patch, inspect the actual
files before assuming that part of the requested changes was applied.

Omit trailing unchanged context-only hunks too. A later policy-table patch
repeated this failure by including an unrelated wrapped sentence as a no-op
hunk. Keep only the edits needed for the objective and verify their context.

VER35ba repeated this with a wrapped sentence from an earlier summary: its
first word was attached to the previous line in the actual file. Re-read the
current paragraph and use its exact line breaks; a failed grouped patch also
skips all later commands in the same throwing tool script.
