---
category: Repo policy / workflow reminders
---

# Record full warehouse parent IDs from Git instead of completing a short hash

The first unpublished Part-stream spec ledger had the correct short main prefix
but a manually completed wrong suffix. The wrong-message ref was preserved and
#23924 recorded the correction before implementation/release. The source tree
was unchanged; only the unpushed message was corrected.

Read the complete parent with git rev-parse and place that exact value in the
Warehouse-Parent trailer. Verify the object and ancestry before release. Do not
reconstruct a40-character ID from memory or copy a partial display. Keep this
metadata check alongside exact-head security and normal queue gating.
