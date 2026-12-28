---
category: Testing & coverage
---

# git treats an unopenable /dev/fd include as ENOENT on Linux but EBADF on macOS

The gitexec tests (#21857 TS, #21868 Perl) were written and passed on Linux only; #21895 fixed Windows. The first macOS run (Wave 38, #21776) failed two of them.

- Perl "git gets no descriptor the build tool inherited" sets `include.path=/dev/fd/N` and asserts the hardened git *succeeds*. On Linux a closed descriptor's `/dev/fd/N` is ENOENT, and git skips a missing include silently. On macOS fdescfs answers EBADF, and git treats every error but ENOENT as fatal ("unable to access '/dev/fd/5': Bad file descriptor"). Both outcomes prove the descriptor was closed; the test now accepts either and still fails on "bad config" (git read it) or a timeout (git blocked on it).
- TS "closes git's standard input" gave the hardened git 5 s. On macOS that git is `/usr/bin/git`, the xcrun shim, because resolveGit refuses a Homebrew git the build user owns, and a loaded runner ran past 5 s. A git that really read the held-open stdin blocks until killed, so a 20 s limit separates slow from leaking without hiding the leak.

Do differently: assert the security property (did git see the descriptor?), not one platform's way of showing it (exit 0). A PR that adds tests touching OS surfaces (`/dev/fd`, `/dev/stdin`, path resolution, ownership) has not passed on an OS whose CI job it never ran; see `a-pr-whose-tests-never-ran-on-windows-has-not-passed-on.md`. Timeouts in such tests are hang guards: size them for the slowest runner.
