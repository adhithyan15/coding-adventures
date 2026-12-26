---
category: Testing & coverage
---

# A tiny deadline that provokes a timeout must not also bound the recovery the test then checks

### What happened

`forme-plugin-host`'s "retires and cleanly relaunches after an init timeout"
test set `requestTimeoutMs: 30` for the whole plugin host, so that the first
plugin, told to ignore `init`, would time out fast. The host then relaunches the
plugin, and the test checks that `run` succeeds on the new process. The same
30 ms deadline covered the relaunched plugin's `announce` and `run`. On a
loaded `windows-2025` runner a fresh Node child could not answer `announce` in
30 ms, so the recovery path itself timed out and the test failed. That happened
on PR #22656, which changes nothing in that package. Linux and macOS passed.

### The fix

The host now uses the test file's usual 1000 ms request deadline. The ignored
`init` still ends after about a second, and the relaunch has room on a slow
runner.

### What to do differently

When a test provokes a timeout and then checks recovery, ask which operations the
short deadline applies to. If one setting covers both the provoked failure and
the recovery, size it for the recovery on the slowest runner, or give the two
phases separate settings. A deadline small enough to make the failure fast is
usually too small for a fresh process to start, and the test then fails on the
slowest platform for a reason unrelated to the change under review.
