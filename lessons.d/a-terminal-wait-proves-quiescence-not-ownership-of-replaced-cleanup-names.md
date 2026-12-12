---
category: Security boundaries
---

# A terminal wait proves quiescence, not ownership of replaced cleanup names

An exact terminal wait proves the sandbox no longer has a live process, but it
does not prove that each pathname in the private run still names the directory
we created. If a top-level build, test, control, tool, or runner name was
replaced, recursively deleting through the run root could erase the replacement
and its unrelated contents.

Before cleanup, compare every tracked directory's held descriptor and current
pathname with its recorded device and inode. Preflight the run root with a fixed
roster: an unexpected top-level name has no held subtree and must stop cleanup.
On any mismatch, close the owned descriptors, retain the whole run tree, and
report its recovery ID. Recurse through the held subtree descriptors, not a
fresh lookup of their run-root names. Keep scratch-tree cleanup bounded by
reading directory names in fixed-size batches; an action can create enough
entries to make an all-at-once name allocation unbounded.
