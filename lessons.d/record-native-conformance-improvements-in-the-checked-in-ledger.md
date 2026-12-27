---
category: Testing & coverage
---

# Record native conformance improvements in the checked-in ledger

A native byte-buffer fix made ten Brainfuck bounds cases pass. The package
smoke tests were green, but the downstream Brainfuck conformance ratchet
failed because its ledger still listed the previous divergences.

Run the downstream ratchet when changing an engine contract. Record improved
cells from the matching run and leave the other engines' entries intact.
