---
category: Security boundaries
---

# Rooted inventories must pin every ancestor and close the final descriptor

Opening a supplied root with one pathname `open` can follow a symlink in any
ancestor. Walk from a trusted directory descriptor and open every component
with `O_DIRECTORY|O_NOFOLLOW`. When a traversal reassigns its current
descriptor, close the old one before reassignment and close the final value
through a closure; a direct `defer close(fd)` captures the original integer and
can leak the last descriptor or close a reused one.

Keep source listing parity separate from execution admission. In N1, `.git` is
skipped when it is a directory, while a regular `.git` leaf is still listed.
Special entries belong in a side list and must not change selector, ignore,
overlay, or nested-package results. Compare the side list only after the same
package exclusions as the ordinary source planner.
