---
category: Testing & coverage
---

# Read-stability checks must compare content metadata without access time

The declared-package adapter compared complete fstat results before and after
reading a verified SDK archive. Its own read updated atime, so an unchanged
archive was incorrectly refused as a concurrent mutation.

Compare device, inode, mode, size, modification time and change time. Access
time is an observation of reading, not evidence that file content changed.
Retain the byte-count and digest checks; excluding atime must not turn an
actual size/content mutation into an accepted snapshot.
