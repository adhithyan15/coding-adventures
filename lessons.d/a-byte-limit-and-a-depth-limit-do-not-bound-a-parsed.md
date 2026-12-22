---
category: Security boundaries
---

# A byte limit and a depth limit do not bound a parsed JSON value tree; count containers in the pre-scan too

Replacing serde with a hand-written reader over a build-a-tree parser kept the
4 MiB byte limit and the depth limit but lost serde's streaming: every
non-empty array or object is a heap allocation (128 B / 224 B) however few
input bytes it takes, so a 4 MiB document of nested `[[[0]]]` members peaked at
about 281 MB (serde: 7 MB), over the 256 MB bar. The reviewer found it; the
crate's own tests had measured only netlist shapes. Fix: the iterative
pre-scan counts containers and refuses over a cap sized from the densest real
document (261,006 containers in 4 MiB, cap 500,000). When a change moves a
reader from streaming to tree-building, measure peak memory on junk shapes
(nested, empty containers, one-member objects), each in a fresh process: freed
tree memory stays resident, so only the first RSS reading in a process is
clean.
