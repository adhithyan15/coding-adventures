---
category: Security boundaries
---

# Validate and record the same corpus manifest snapshot before training

Early security review found the trainer validated a corpus manifest, then read
it again to record provenance. A replacement between reads could bind validated
data to another hash. Capture once and pass those exact bytes into validation.
Also enforce the stated seed, context, tier and clinical-validation limits
before regeneration/allocation; byte bounds alone do not enforce those types.
