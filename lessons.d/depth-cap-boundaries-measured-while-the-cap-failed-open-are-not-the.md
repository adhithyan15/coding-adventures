---
category: Compiler / VM / language pipeline
---

# Depth-cap boundaries measured while the cap failed open are not the cap's boundaries

Several Dart language parsers pin "N levels parse, N+1 are refused" boundary
tests against an explicit `maxDepth`. They were measured while the shared
`GrammarParser` refusal was an ordinary no-match (#22210). When a speculative
branch tripped the cap, an enclosing alternative backtracked past it and the
parse still succeeded, so a "boundary" was really the depth at which every
reading tripped the cap.

Making the refusal fatal moved these boundaries:

- apl, j, axiom and css dropped by one level, or two for axiom's unary
  chain, because a speculative branch goes a rule or two deeper than the
  reading that wins.
- c dropped from 21 nested parentheses to 6 at `maxDepth` 128. The C grammar
  parses a parenthesised operand speculatively at a shallow depth and then
  replays it from the memo at a deeper one. The descent stayed under 128
  rules, but the tree for 21 levels was 358 nodes tall. Once tree height is
  bounded too, the cap means what it says.
- excel and vhdl rely on their own 64-level token pre-check and passed no
  `maxDepth`. The new default stops them at 24 and 26 levels, and even the
  ceiling of 1,024 stops them at 34 and 35 under the frame limit. Their
  64-level inputs had about 2.5 times stack headroom, not four.

What to do: a boundary test proves only what the guard enforced when it was
measured. After fixing a fail-open guard, re-measure every boundary pinned
against it. Before trusting a pinned boundary, check that the guard bounds the
thing you care about (the stack, the tree height), not just a counter.
