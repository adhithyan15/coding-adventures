---
category: Testing & coverage
---

# Do not test a maximum length through an allocating public decoder

A maximum-sized count can turn a decoder regression test into a process-wide allocation hazard. Even when the correct implementation rejects before reserving, the public path is allocating; a guard-removal mutant or a future ordering bug could request huge storage and terminate the test process before an assertion runs.

Use small, bounded inputs for the public regression. For a return-count guard, a count of eight with no values demonstrates rejection in the real decoder, while a count of two with one encoded value is enough to distinguish the guard from a value-decoding failure in an isolated mutant. Never route a maximum count through an allocating public decoder or its mutant. Keep larger domain checks in a non-allocating oracle or a separately bounded model.
