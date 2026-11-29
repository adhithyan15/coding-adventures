# ftl-checkpoint-bank-reader (Go)

This read-only package admits one checkpoint bank. It reads the first committed
FTLC fragment once, derives the exact reservation, reads and validates the
matching authority page, and then reassembles the remaining fragments. It binds
the FTLC trailer checksum and mixed-record cursor rank before returning an owned
candidate. It never examines the other bank or writes media.
