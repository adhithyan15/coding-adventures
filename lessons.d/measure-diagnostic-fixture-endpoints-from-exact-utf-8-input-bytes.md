---
category: Rust
---

# Measure diagnostic fixture endpoints from exact UTF-8 input bytes

An uncompiled diagnostic test gave a five-byte incomplete source a six-byte
end offset. Source review caught the mistaken expected value before execution;
there was no failing or passing native test observation to claim.

Check diagnostic intervals against the exact UTF-8 input, including every
quote and delimiter. Keep explicit expected byte spans where they test the
contract, verify character boundaries, and distinguish a corrected test value
from an observed regression failure or a successful qualification run.
