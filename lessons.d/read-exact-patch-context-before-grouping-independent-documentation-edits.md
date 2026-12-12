---
category: Repo policy / workflow reminders
---

# Read exact patch context before grouping independent documentation edits

A multi-file patch added new documentation alongside an update whose assumed
heading did not exist. Context verification rejected the patch, including the
independent additions. Read the current heading first, then use exact context
or separate unrelated additions. After any rejected patch, inspect the actual
files before assuming that part of the requested changes was applied.
