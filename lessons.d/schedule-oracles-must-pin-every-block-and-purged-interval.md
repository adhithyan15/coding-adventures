---
category: Testing & coverage
---

# Schedule oracles must pin every block and purged interval

Checking only the first time block leaves room for later blocks to repeat the
same starts while still passing broad role-boundary checks. Record a literal
schedule for every role, block, start, length and anchor, then assert each
context-plus-gap interval fits its nominal block and is pairwise disjoint from
its peers.
