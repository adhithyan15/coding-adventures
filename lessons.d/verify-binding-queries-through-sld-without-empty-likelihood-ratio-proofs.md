---
category: Testing & coverage
---

# Verify binding queries through SLD without empty likelihood-ratio proofs

The first medical-shorthand integration run found all eleven citation checks
passing but `fully_verified:false`. Unlike `adj-lang-cli`, `adj-verify` sent
variable-binding queries to the likelihood-ratio differential as well as SLD.
The differential emitted empty placeholder proofs with no verified citations.
Partition binding queries after their SLD verification, sharing the CLI's
variable detector. Keep ground hypotheses in the LR path, and add mixed-query
regressions so removing the LR pass cannot masquerade as the fix.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
