---
category: Compiler / VM / language pipeline
---

# A payload-slice offset is distinct from the decoded bytecode offset

Adding `offset` as a checked-slice parameter to the PROGRAM_CHUNK decoder put
it in the same Java method scope as the decoded payload's own u32 `offset`.
The compiler rejected the duplicate local. Name the two coordinates by role,
such as `sliceOffset` and `bytecodeOffset`, so their meanings stay clear.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
