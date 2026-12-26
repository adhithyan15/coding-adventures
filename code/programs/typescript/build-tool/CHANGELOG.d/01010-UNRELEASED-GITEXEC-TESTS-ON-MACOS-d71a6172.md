## Unreleased - gitexec tests on macOS

- Tests only. The "closes git's standard input" test gives the hardened
  `runGit` 20 s instead of 5 s (and the test 60 s), and reports git's stderr
  on failure. On the macOS runner the hardened git is `/usr/bin/git`, the
  xcrun shim (a Homebrew git owned by the build user is refused), and a
  loaded runner took more than 5 s. A git that really read the held-open
  stdin blocks until killed, so the longer limit hides nothing.

