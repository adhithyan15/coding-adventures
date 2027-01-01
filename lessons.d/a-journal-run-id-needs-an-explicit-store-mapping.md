---
category: Repo policy / workflow reminders
---

# A journal run ID needs an explicit Store mapping

The journal allocates its own contiguous run-evidence IDs, but has no Store
binding or callback that proves those IDs match a Store attempt. Calling them
Store-local can imply an integration guarantee that does not exist. Name IDs
for the component that actually allocates them, and require a later adapter to
prove identity, refusal, and recovery alignment before claiming a mapping.
