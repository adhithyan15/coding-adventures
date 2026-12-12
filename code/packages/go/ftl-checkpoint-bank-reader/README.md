# ftl-checkpoint-bank-reader (Go)

This read-only package admits one checkpoint bank. It reads the first committed
FTLC fragment once, derives the exact reservation, reads and validates the
matching authority page, and then reassembles the remaining fragments. It binds
the FTLC trailer checksum and mixed-record cursor rank before returning an owned
candidate. It never examines the other bank or writes media.

`Read` preserves the version-one authority contract. `ReadVersioned` uses the
same physical read order and checkpoint checks while exposing checked
predecessor generation and leading-block erase evidence from version-two
authority pages.

`ReadVersionedFrame` returns the detached raw FTLC bytes bound by a versioned
authority. Its caller-supplied length declaration receives an owned copy of
the first fragment payload, and the caller selects the frame codec.
