---
category: Testing & coverage
---

# A deep graph fixture must distinguish total definitions from rooted chain depth

A partial-graph test contained4096 definitions: a4095-node rooted chain plus one
unobserved definition. Its assertions covered those quantities correctly, but
the test name and spec called it4096-node depth. Correct the spec before the
name/docs and report both populations explicitly. Adding an unresolved node to
a maximum-depth chain would exceed the unchanged per-function definition cap.

Derive boundary claims from literal assertions, distinguishing total nodes,
reachable nodes and chain depth. Passing coverage does not validate a test's
name. A failed patch context during this correction also required rereading
the exact nearby lines before retrying; no partial edit had been applied.
