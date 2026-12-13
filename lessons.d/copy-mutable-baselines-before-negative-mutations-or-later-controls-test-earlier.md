---
category: Testing & coverage
---

# Copy mutable baselines before negative mutations or later controls test earlier failures

A coverage negative test assigned its saved build dictionary directly to the
live fixture before changing its native packet. That also changed the saved
baseline, so a following source-pin test could refuse at the earlier native
identity guard instead. Review caught the alias despite passing assertions.
Deep-copy a saved baseline before each mutation and restore every peer modified
by a multi-object control. A passing negative assertion alone does not prove
which guard it exercised; require the expected fixed refusal reason too.

Use the exact path printed by `lessons.py new` when filling a shard: long titles
produce truncated filenames. An attempted patch using the whole title slug
failed atomically, leaving its placeholder until the printed path was used.
