---
category: Testing & coverage
---

# Lower planner boundary vectors are not all reachable journal states

A lower-level planner may accept offsets that its public caller can never
produce. When testing an upper-layer append-only format, derive reachable
states from the canonical initial cursor and actual record sizes; do not label
every lower boundary vector as upper-layer coverage or invent an arbitrary
starting offset to reach it.

For fixed 64-byte journal events in 32 KiB LevelDB blocks with seven-byte
fragment headers, the offset-zero cursor has an initial transient and then a
3,230-record period. Only zero and four bytes of padding are reachable, with
the first four-byte gap before record 3,230. Test all padding widths and the
exact-seven split separately as record-planner contract vectors. Keep the
journal test on its reachable zero/four states and include a recurrence witness.
