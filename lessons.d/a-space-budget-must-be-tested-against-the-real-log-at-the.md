---
category: Rust
---

# A space budget must be tested against the real log at the exact worst case

A hand-written next-fit packer promised that compaction would never answer
`Full`. It assumed a 32-byte segment header (the format's is 40), packed records
in a different order from the one the snapshot writes, and left out one hold.
Sampled tests passed; only a sweep that fed `Log::compact` records of exactly
the worst-case sizes, into exactly the reserve the packer asked for, over many
segment sizes, showed it. Test a budget against the real writer, in its write
order, with a second compaction over the first.
