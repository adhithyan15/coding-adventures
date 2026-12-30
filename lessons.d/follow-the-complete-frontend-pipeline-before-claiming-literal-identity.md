---
category: Compiler / VM / language pipeline
---

# Follow the complete frontend pipeline before claiming literal identity

The first Pomsky CPU parity run compared authored literal values directly with
official output. CR and multiline CRLF differed. Quote decoding and Literal::new
were correct, but they were not the final semantic stage: pinned Regex::codegen
rewrites CR per literal, eagerly consuming the following scalar. Consecutive CR
and adjacent-literal cases distinguish this from global newline normalization.

Trace the complete public compiler path, including late emission, before
asserting that syntax-level values are matching values. Keep source/raw oracle
records immutable, report every mismatch and add independent distinguishing
cases. Implement the established transformation at the owning frontend, retaining
original spans; never globally normalize the VM or edit an oracle to agree with
the first implementation. Source preprocessing was only an early hypothesis,
not the discovered behavior.
