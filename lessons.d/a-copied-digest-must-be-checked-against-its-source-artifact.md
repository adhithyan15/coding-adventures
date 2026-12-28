---
category: Testing & coverage
---

# A copied digest must be checked against its source artifact

A manually copied expected hash can be off by one hex digit while the source
file, audit receipt and implementation remain correct. Before using a digest
as a positive oracle, compare it with an independently computed hash of the
exact authorized artifact and retain the command or receipt that establishes
the value. Negative controls can still produce authentic failures when the
positive precondition is wrong, so label those failures separately and repair
the oracle before treating a future pass as acceptance evidence.
