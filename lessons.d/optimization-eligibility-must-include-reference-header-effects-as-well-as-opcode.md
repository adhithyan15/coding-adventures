---
category: Compiler / VM / language pipeline
---

# Optimization eligibility must include reference header effects as well as opcodes

An initial literal bulk profile inspected the lowered instruction shape but
omitted auxiliary header state. A valid scan repeated exactly zero times left
a stop table in `Program.scans`, even though its opcodes were identical to a
plain literal. The reference VM reserved scanner workspace from the header;
the scalar bulk path did not. On the small `ab` case, matching agreed but
workspace usage was 592 versus 536 bytes.

The first profile must admit the complete reviewed header, not just opcode
words. Reject auxiliary tables and history/obligation flags before provider
callbacks. Destructure `Program` without `..` so new fields force review, and
gate a proven charge schedule to its explicitly supported VM ISA instead of
automatically following the current ISA constant. Keep valid-but-ineligible
computations on reference execution.

Test dead constructs that leave metadata, not only straightforward live
literals. Compare results, all resource counters and first failures. A shared
workspace formula in a test model is an assumption, not an independent proof
that every admitted program has that workspace behavior.
