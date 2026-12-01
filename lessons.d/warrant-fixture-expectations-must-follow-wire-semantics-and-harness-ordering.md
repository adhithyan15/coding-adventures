---
category: Testing & coverage
---

# Warrant fixture expectations must follow wire semantics and harness ordering

I wrote fixture expectations from Rust-looking spellings and source registration
order without checking how the Warrant reader and TF01 harness interpret them.
In Warrant, `b"bb"` denotes the single byte `0xbb`; it is not the two ASCII
bytes `0x62, 0x62`. Native tag bits also have to survive the declared fault
transformation, or the test exercises a different value from the one its name
suggests. Separately, TF01 may shuffle TAP execution, so a manifest's
registration order need not match the TAP point order.

Derive expectations from the protocol's byte and tag rules, and check that a
faulted value still has the intended native tag. Treat the manifest as the
authoritative registration sequence; for TAP, check contiguous point numbers
and exact test-ID membership without requiring execution order to match the
manifest.
