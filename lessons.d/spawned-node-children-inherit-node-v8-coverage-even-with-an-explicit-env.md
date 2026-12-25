---
category: Testing & coverage
---

# Spawned Node children inherit NODE_V8_COVERAGE even with an explicit env, and merging their reports miscounts the parent

### What went wrong

Node copies `NODE_V8_COVERAGE` into a child process even when `spawn` is given
its own `env`. Two effects. The sandbox launcher's "minimal environment" handed
the plugin supervisor a host directory path and an order to write into it. And
CLI tests that spawned the real launcher had the child's report merged into the
parent's, which lowered the parent's function percentage by about fifteen
points.

### What to do

Set `NODE_V8_COVERAGE: ""` in any environment built for an untrusted child, and
in test helpers that spawn a program under test only for its behaviour. To
check what a child really sees, assert on its whole environment instead of
planting a sentinel in `process.env`.
