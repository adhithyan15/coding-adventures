---
category: Testing & coverage
---

# Score observer calls after advancing the intended training phase

Forward scoring records the projection built from the current training state.
After the first update, the unmodified expected weight is therefore the
current `run.state` weight, not the initializer or a hard-coded value. When a
recorder deliberately changes that projection, compare it with the same
phase's state plus the documented mutation. Advance each run and score it at
explicit phase boundaries so interleaved recorder isolation is observable.
