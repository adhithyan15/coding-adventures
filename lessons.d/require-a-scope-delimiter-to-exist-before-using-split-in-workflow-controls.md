---
category: Testing & coverage
---

# Require a scope delimiter to exist before using split in workflow controls

The neighboring npm preservation check split at an assumed Python job name.
The actual name was publish-python-pure; splitting on an absent string silently
retained every later job, so the check's scope was wider than stated. Read the
real identifier and assert the delimiter occurs exactly once before splitting.
Negative controls and literal layout guards must fail on unknown boundaries,
not quietly reinterpret the rest of the workflow as part of one job.
