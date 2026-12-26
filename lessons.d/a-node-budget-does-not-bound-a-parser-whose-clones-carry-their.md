---
category: Security boundaries
---

# A node budget does not bound a parser whose clones carry their attributes, so charge attribute count and size per clone

parse5 had byte and node limits, yet 733 KB of markup took over 100 seconds
(#22713). The HTML5 adoption agency clones formatting elements with all their
attributes, and parse5 sorts and joins every name and value for each clone, so
the cost is attributes x clones.

The fix charges both in the tree adapter's `createElement`, which every clone
passes through: the number of attributes, and the length of their names and
values. Count alone is not enough: one 700 KB value cloned thousands of times is
just as slow.

When a limit bounds how many things are built, ask what one thing costs and
whether input can make copies of it. Time a probe that maximises both at once.
