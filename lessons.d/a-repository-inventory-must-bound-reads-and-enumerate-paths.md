---
category: Security boundaries
---

# A repository inventory must bound reads and enumerate paths

**What went wrong.** The diagram candidate inventory called `read_bytes()`
before checking the 1 MB limit and followed tracked symlinks. A large file was
fully allocated before being skipped, and a symlink to an unbounded source
could keep the scanner reading indefinitely. Enumerating every tracked path
without a byte or entry budget would create a similar unbounded-work path.

**Fix.** Open tracked paths descriptor-relatively with no-follow semantics,
reject symlink and non-regular components, compare the opened inode to the
pre-open stat, and read in bounded chunks. Bound total path enumeration, path
bytes, aggregate reads, per-file size and candidates. Mark the generated report
incomplete and list skip reasons whenever any limit, decode failure or file
race prevents coverage; never present a partial scan as the whole repository.

Add harmless tests for oversized regular files, leaf and parent symlinks,
non-regular files, growth during a read, budget exhaustion and deterministic
regeneration. Do not test by reading special device files.

