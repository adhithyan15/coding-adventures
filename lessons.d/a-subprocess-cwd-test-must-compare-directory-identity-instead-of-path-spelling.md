---
category: Cross-platform & Windows BUILD_windows
---

# A subprocess cwd test must compare directory identity instead of path spelling

**What failed.** The Warrant negative-control test passed a temporary path to a
child process and compared the child's `os.getcwd()` text to
`os.path.realpath(tmp)`. On macOS the runner's `/var/folders/...` spelling
differs from `/private/var/folders/...`; Windows can similarly report the long
form for a temporary path supplied through an 8.3 alias such as
`C:\Users\RUNNER~1`.

**The fix.** While the temporary directories still exist, compare the child
cwd to the requested directory with `os.path.samefile`. Preserve the original
child-only environment and parent-environment assertions. Include a symlink
alias case where the platform permits directory symlinks, and prove the same
identity check rejects a distinct temporary directory.

**Do differently.** `cwd` is a filesystem identity, not a portable string.
When a subprocess reports its current directory, compare filesystem identity
while both paths are live rather than forcing canonical text spellings to
match. Linux success alone does not exercise macOS or Windows path aliases.
