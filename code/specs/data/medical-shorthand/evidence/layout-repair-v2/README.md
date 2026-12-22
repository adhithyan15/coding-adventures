# Layout repair v2: diagnosis and training evidence

The [specification](../../../../ADJ-LAYOUT-REPAIR-CURRICULUM-V2.md) fixes the new
data and evaluation protocol. The paired diagnostic uses development scenarios
only and records/rechecks its semantic software epoch. Canonicalizing the same
64 meanings improves the v1 reader from 24% to 100% F1; an unfamiliar metadata
control scores 0%. This demonstrates a format/binding weakness in controlled
synthetic notes, not medical accuracy.

The new generator adds 200,000 repair TRAIN notes and retains all 100,000 prior
target TRAIN bytes. Old development/test remain excluded regression endpoints.
Fresh development/test are frozen before gradients. This directory initially
contains diagnosis and preflight tests; completion records and final
reader/results are published only after the actual run finishes. Original v1
evidence stays unchanged.
