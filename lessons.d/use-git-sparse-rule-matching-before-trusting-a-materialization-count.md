---
category: Repo policy / workflow reminders
---

# Use Git sparse rule matching before trusting a materialization count

A custom path predicate predicted 41,924 selected files, but Git selected
111,783. A broad `*.md` rule plus a directory-only negative pattern did not
exclude the intended learning leaves. The inode watchdog terminated only the
owned checkout before capacity exhaustion; this was setup failure, not a
source-test negative control. Its interrupted zero-length file was preserved
separately rather than assumed to be a complete baseline file.

Use the installed Git's `sparse-checkout check-rules -z --no-cone --rules-file`
over the full original tracked path list before materializing anything. Compare
the complete returned set with the measured closure, not just a count. Explicit
positive Markdown prefixes gave exactly the planned set with no extra or
missing paths. Preserve failed rules/results; inventory every observed file
against Git and retain interrupted bytes before scoped recovery. Then verify
physical modes/blobs, index identity, resource headroom and clean status.
