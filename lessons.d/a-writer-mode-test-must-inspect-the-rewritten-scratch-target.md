---
category: Testing & coverage
---

# A writer mode test must inspect the rewritten scratch target

An atomic-writer regression compared the mode of a copied temporary file with
an unrelated checked-in source file. `shutil.copyfile` creates its destination
using the process umask, so a restrictive umask made the scratch copy `0600`
while the source remained `0644`. The test then failed even though the writer
preserved the scratch target's own mode correctly.

Capture the destination path's mode immediately before the writer and compare
that same path after the atomic replacement. Exercise an explicit non-default
mode and the usual `0644` mode where the platform supports them. Also prove the
writer changed the intended data, such as checking that a newly generated root
appears; a successful return code may mean the writer found nothing to do.

Do not use a separate source file's mode as the expected value for a temporary
copy. The operation under test is whether the writer preserves the destination's
actual pre-write mode while replacing its contents.
