---
category: Testing & coverage
---

# A storage fake must model a process crash separately from a power cut

**What went wrong.** `record-log` passed a crash-at-every-call sweep, yet a
reviewer lost committed records with one ordinary sequence: `compact` wrote
its end-of-snapshot record and the process was killed before the sync; the
next process's `open` read that record from the page cache, judged the
snapshot complete and erased the old segments; then the power failed before
`open` synced. The fake medium's `reboot` promoted every unsynced byte to
durable, so "process crash, then power cut" could not be expressed and the
erase-before-sync bug was invisible. The same unit also showed that flipping
bytes only *before* a recovery step misses rot in what recovery writes: one
flipped bit in the salvage marker cleared the "salvaged" flag.

**The fix.** The fake now has two fault kinds: a process restart keeps
unsynced bytes pending (still readable), and a power loss drops them. The
crash sweep combines both (crash at call k, restart, then lose unsynced), and
`open` syncs every segment a decision relies on before erasing anything. A
second test flips every byte of the medium after salvage and requires each
reopen to be refused or to report "salvaged", never a clean success.

**What to do differently.**

- Give every storage fake at least three failure modes: process crash (cache
  survives), power loss (cache lost) and media rot, and sweep combinations of
  them, not one at a time.
- Run rot tests on the state *after* each recovery or repair step, not only
  on the damaged input it starts from.
- When a fix adds a new on-medium record, re-run the full crash and rot
  sweeps: here the fix for one bug (an extra record written on reopen)
  consumed the spare segments and wedged compaction until the design was
  restated as rules (open never starts a segment; crashes cost no free
  segments; durable before erase).
