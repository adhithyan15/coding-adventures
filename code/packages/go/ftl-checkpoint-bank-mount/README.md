# FTL checkpoint bank mount

Selects a durable checkpoint, restores its mixed-record cursor, reads only the
selected bank's suffix, and reconstructs mapping owners from accepted records.
The mounted state also carries the exact last mixed observation and every new
suffix erase intent in physical order, with independently owned stale masks.

`MountVersioned` uses the versioned bank selector, including a verified
predecessor lead-erase cut, then runs the same suffix scan and mapping replay.
It returns predecessor generation and lead erase count only after the complete
mount succeeds. Version-one checkpoints leave those fields zero, and any
selected-suffix refusal returns a zero state.
