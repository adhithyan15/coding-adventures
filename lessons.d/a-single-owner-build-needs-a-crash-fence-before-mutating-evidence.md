---
category: Testing & coverage
---

# A single-owner build needs a crash fence before mutating evidence

An OS lock releases when its owner dies, but a launched child may still be
terminating or writing the evidence file. A new owner that acquires the lock
and clears evidence immediately can race that old writer. Persist a dirty state
before the first mutating child and refuse a new run while the state is dirty.
Reset it after an orderly pass or failure only when every launched process tree
is confirmed quiescent and no further dispatch can occur. If teardown is
interrupted or uncertain, leave the fence dirty; do not recover from a stale
PID or elapsed time. Keep the lock namespace stable across temp-directory
overrides and never unlink a persistent lock file that another process may
have opened.
