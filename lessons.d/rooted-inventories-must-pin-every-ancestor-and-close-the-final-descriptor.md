---
category: Security boundaries
---

# Rooted inventories must pin every ancestor and close the final descriptor

Opening a supplied root with one pathname `open` can follow a symlink in any
ancestor. Reject raw `..` components before `Abs` or `Clean` can erase them,
then walk from a trusted directory descriptor and open every component with
`O_DIRECTORY|O_NOFOLLOW`. Duplicate descriptors with `F_DUPFD_CLOEXEC` so the
close-on-exec flag is atomic. When a traversal reassigns its current descriptor,
close the old one before reassignment and close the final value through a
closure; a direct `defer close(fd)` captures the original integer and can leak
the last descriptor or close a reused one.

Keep source listing parity separate from execution admission. In N1, `.git` is
skipped when it is a directory, while a regular `.git` leaf is still listed.
Special entries belong in a side list and must not change selector, ignore,
overlay, or nested-package results. Keep raw matching special names until the
same `.build` and nested-package exclusions as the ordinary source planner
have run; a generic path filter can reject a reserved name that N1 would have
excluded before execution admission. Read selected input bytes with the smaller
of the per-file limit and remaining aggregate budget, and count only selected
inputs toward that budget.
