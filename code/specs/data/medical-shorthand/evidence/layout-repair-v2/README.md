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

`threshold-diagnostic/` retains all twelve saved prediction payloads from a
development-only threshold sweep. At the same threshold 0.0 the v1 reader scores
23.03% grounded F1 versus 28.23% for the earlier parent; its published 0.7
operating point scores 19.51%. Thus confidence selection contributes to the
regression alongside the persistent span/time failures. This diagnostic changes
neither the model nor the new training/evaluation protocol.

`RUN.json` now records the detached CPU job and `preflight.json` verifies the
original cache, exact v1 parent, completed new corpus and 43,750-update plan.
Generation completed successfully after an external SIGKILL interrupted the
first attempt; `recovery-validation.json` confirms the completed shards are
byte-identical. The interrupted attempt had no final corpus manifest and was
never used for training. Final v2 results are still pending.
