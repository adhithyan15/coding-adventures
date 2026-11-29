# FTL checkpoint bank mount

Selects a durable checkpoint, restores its mixed-record cursor, reads only the
selected bank's suffix, and reconstructs mapping owners from accepted records.
The mounted state also carries the exact last mixed observation and every new
suffix erase intent in physical order, with independently owned stale masks.
