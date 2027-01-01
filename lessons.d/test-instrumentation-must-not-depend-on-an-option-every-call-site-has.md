---
category: Testing & coverage
---

# Test instrumentation must not depend on an option every call site has to remember, and a harness must not discard the output of a case it can fail

`awk/board_vm_session`'s coverage run failed in `lost-dir` with only
`the case did not reach close`, which read like a race in the FIFO cleanup it
tests. It was not: the line-coverage copy of the library wrote to `-v covfile=`,
the case did not pass it, and the END block exited 2. Without `--coverage`, 0 of
300 runs failed; with it, 200 of 200.

Hand tool settings to every child through one exported variable, add a check
that the instrumented copy exits like the original, and print a failing case's
status and output. Reproduce with the exact BUILD command before hunting a race.
