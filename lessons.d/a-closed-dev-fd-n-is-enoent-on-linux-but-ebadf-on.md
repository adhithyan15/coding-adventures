---
category: Testing & coverage
---

# A closed /dev/fd/N is ENOENT on Linux but EBADF on macOS, and git treats only a missing include as skippable

**What went wrong.** The Perl build tool's hostile test `git gets no
descriptor the build tool inherited` (`t/18-gitexec.t`) planted a
`include.path = /dev/fd/N` and asserted that the hardened `run_git`
*succeeds*. On Linux a descriptor that was not inherited makes `/dev/fd/N`
`ENOENT`, and git silently skips a missing include, so the test passed. On
macOS the same path is `EBADF`, which git treats as fatal
(`fatal: unable to access '/dev/fd/5': Bad file descriptor`), so the test
failed on `build (macos-latest)` even though the build tool behaved
correctly (#21949). The PRs that added the test had no macOS run, so the
first unrelated PR to rebuild the Perl build tool on macOS went red.

**The fix.** Assert the property, not a proxy for it: git must never show the
inherited content's parse error (`bad config`), and it either succeeds or
reports the descriptor as closed.

**Do differently.** When a test checks that something was *not* inherited or
*not* read, do not assert the success of the operation. Assert that the
hostile content never surfaced. `/dev/fd`, `/proc` and error codes for
closed or missing files differ between Linux and macOS, so a "succeeds" check
is a Linux-only check.
