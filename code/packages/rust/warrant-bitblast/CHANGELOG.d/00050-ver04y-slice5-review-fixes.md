# 0.1.2: slice 5 review fixes (#21620)

- An aggregate `==` or `if` now costs one unit of the node budget per leaf, and asks
  the backend's budget before each, so wide records are bounded even on a backend with
  no budget of its own (`W0813`).
- `lower_flat` and `lower` compare the argument count before any leaf name is built;
  `lower` refuses a multi-leaf result before lowering the body.
- Tests: tuples with same-typed components (a swapped or off-by-one component now fails
  the differential), the per-leaf budget, the count refusals, and the refusals only a
  hand-built tree reaches.
