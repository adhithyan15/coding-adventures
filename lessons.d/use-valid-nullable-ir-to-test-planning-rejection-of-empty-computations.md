---
category: Testing & coverage
---

# Use valid nullable IR to test planning rejection of empty computations

A checked-plan test tried to compile an empty literal, then assert that the
planner refused it. IR validation already rejects empty literal nodes, so the
test failed in fixture setup and never reached the planner.

Represent an empty computation with valid nullable IR, such as a nonempty
literal repeated exactly zero times. Keep malformed-IR refusal tests separate
from supported-IR/profile refusal tests. A zero-repetition wrapper does not
make an invalid child valid: the validator still inspects the child.
