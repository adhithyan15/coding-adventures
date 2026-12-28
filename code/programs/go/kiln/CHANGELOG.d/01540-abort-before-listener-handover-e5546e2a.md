# Abort before the exec-listener hand-over

Re-check abort after publishing a received listener, so a supervisor aborted
while waiting cannot leave the descriptor open until final cleanup. The run
still reports `exechead-failed`; action acceptance is unchanged.

Adds a deterministic namespace-free descriptor-lifetime regression: a pipe
writer travels through the real hand-over and must close before `Finish`.
The regression failed before the fix and passed ten consecutive runs after it.
