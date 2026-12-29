---
category: Python
---

# Toy loss parity needs a nondegenerate change control

A toy loss parity check can pass while its inputs make a proposed change invisible.
The first endpoint-weight fixture used equal class gaps across bytes; alpha changes
therefore preserved the scalar loss. A strengthened attempt accidentally collected
each value twice and compared a case with itself. Both attempts were retained.

Use nonuniform byte/class logits, compare each value/gradient with an independent
reference, require a changed BIO term/gradient, and separately prove all seven
attribute terms/gradients unchanged. Alpha0 must remain exactly the base objective.
These are toy-logit derivatives, never model/optimizer updates or a training run.
