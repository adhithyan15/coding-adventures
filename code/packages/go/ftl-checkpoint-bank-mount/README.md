# FTL checkpoint bank mount

Selects a durable checkpoint, restores its mixed-record cursor, reads only the
selected bank's suffix, and reconstructs mapping owners from accepted records.
