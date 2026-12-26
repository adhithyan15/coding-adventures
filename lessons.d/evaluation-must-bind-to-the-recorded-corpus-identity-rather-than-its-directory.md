---
category: Testing & coverage
---

# Evaluation must bind to the recorded corpus identity rather than its directory

Security review caught an artifact helper loading a valid synthetic corpus from
the expected path without comparing its identity to the completed training run.
A replacement corpus at that path would make optional scores look like results
on the original test set. Capture manifest bytes once, validate those same
bytes, and match their digest against both the run report and selected checkpoint
before inference. Retain exact report bytes and their digest when packaging.
