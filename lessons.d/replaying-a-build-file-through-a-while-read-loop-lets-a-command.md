---
category: Repo policy / workflow reminders
---

# Replaying a BUILD file through a while-read loop lets a command swallow the remaining lines

When a BUILD file is replayed with
`grep . BUILD | while read -r l; do bash -c "$l"; done`, any command that reads
stdin (a cargo test harness, a child process) consumes the rest of the pipe. The
loop then exits 0 having run fewer lines than the BUILD file has.

**Fix.** Run each line as `bash -c "$l" < /dev/null`; feed the loop from a file
rather than a pipe; and assert that the number of lines run equals
`grep -v '^#' BUILD | grep -c .`.

**Seen.** 2026-12-16, lang-aot BUILD: only line 1 of 7 ran, with rc=0, and the
loop reported success.
