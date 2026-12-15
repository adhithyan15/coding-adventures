---
category: Rust
---

# A recursion guard that counts calls does not bound a tree built by a loop

warrant-grammar's parser had a recursion guard (`max_depth`, 64), yet `a + a + ... + a` with
700 terms aborted a 2 MB debug thread (issue #21525). The guard counts nested *calls*; a
left-associative operator chain is folded in a `while` loop, which makes no calls, so an
N-term chain is an N-level tree at call depth 1. Only the node quota stopped it (about 21,800
levels), and every recursive walk after the parser, plus the AST's own `Drop`, overflowed
first. Raising or lowering each walk's own cap treats the symptom; four walks had four caps.

Fix: bound the tree depth where the tree is built. Each loop carries the depth of the tree so
far and measures only the new operand with a walk that stops at the cap (carrying it avoids
re-measuring the whole tree each step, which is quadratic). Then every later walk is bounded
for free.

Do differently: when a parser has a depth guard, also ask which constructs build depth
without calling (operator loops, postfix loops, repetition folds) and test each at limit,
limit + 1 and far past it, in a debug build on a 2 MB thread. A test that passes in release
on the default 8 MB stack proves nothing about this class.
