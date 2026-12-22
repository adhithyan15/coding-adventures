---
category: TypeScript / JavaScript
---

# A recursive interpreter's stack cost per level is set by its widest frame, and one big switch method reserves every case's registers in every frame

The TypeScript `GrammarParser` needed a depth limit with four times
headroom below the real stack overflow (#21928). Measured with the limit
removed, nested JSON arrays overflowed Node's default 984 KB stack at only
569 open rules, which would have allowed a limit of 142: about 7 nested
parentheses in the ts5.8 grammar, too few for ordinary code.

`node --print-bytecode --print-bytecode-filter=<name>` showed why.
`matchElementBody` was one method with a `switch` over every element kind,
and V8's bytecode frame reserves registers for all cases at once: 39
registers, 312 bytes, in every frame on the descent, though each call used
one case. A rule level holds several such frames (alternation, sequence,
optional, rule reference), so that one method was two thirds of the stack.

Fix: a small dispatcher plus one method per element kind (each frame 32 to
56 bytes), and the post-descent work of `parseRule` (memoizing, left
recursion growth, node building) moved into a helper that is only on the
stack after the body returns. Same behavior; JSON went from 569 to 1,110
open rules, and the limit could be 256.

What to do:

- Before picking a recursion limit, measure the overflow depth with the
  limit removed, in a fresh process (cold frames are the largest; a warm
  JIT went 1.5x deeper), over every grammar or input shape that recurses.
  Pin the headroom with a test that re-measures it.
- If the headroom is too thin, look at frame sizes before lowering the
  limit. Keep each function on the recursive path narrow: split wide
  `switch` statements into per-case methods, keep cold work out of frames
  that stay on the stack, and prefer indexed loops to `for...of`.
- Avoid `push(...items)` with input-sized arrays: spread call arguments
  live on the stack too.
