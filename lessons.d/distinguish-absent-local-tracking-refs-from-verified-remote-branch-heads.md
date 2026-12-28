---
category: Repo policy / workflow reminders
---

# Distinguish absent local tracking refs from verified remote branch heads

A fresh remote branch read does not imply that the clone has a corresponding
remote-tracking ref. A narrow fetch configuration can omit it. An attempted
compare-and-swap against an assumed old local value stopped after an independent
same-tree update of the owned unpublished local branch had already succeeded.

Inspect each ref's actual state independently. Create a missing local tracking
receipt only with an absent-ref guard; update an existing one only against its
observed value. A ref outside the fetch mapping also may not be accepted by
upstream-configuration helpers. Verify remote containment and retain an exact
local archive before normal branch deletion. Never force a remote update to
repair local bookkeeping.
