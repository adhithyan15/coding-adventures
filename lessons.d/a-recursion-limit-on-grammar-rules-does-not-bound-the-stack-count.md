---
category: TypeScript / JavaScript
---

# A recursion limit on grammar rules does not bound the stack; count the frames every recursive path passes through

The first depth limit for the TypeScript `GrammarParser` (#21928) counted
open rules, and its headroom was measured on the repository's grammars:
JSON arrays overflowed Node's stack at 1,110 rules, so 256 looked like 4.3
times headroom. Security review showed the stack cost of a rule level is
not a constant. Between one rule and the next the parser holds a frame for
every grammar element on the path, so a grammar with 20 nested wrapper
elements per rule overflowed at 156 open rules, under the limit, and a
left-recursive grammar (growth puts `finishRule` on the descent path) at
943. Re-measuring found an in-repo grammar under 4x too: q's `if` nesting
overflowed at 774 rules, 3.0 times the limit.

Fix: a second counter, of frames, kept in `matchElement`, which every
recursive path passes through (2 per element, 1 per open rule, 1 while a
left-recursive match grows), capped at `maxRuleDepth * 5`. Counted in
frames, every grammar measured overflowed at 6,783 or more on x64 Linux and
5,819 or more on a macOS arm64 runner, so the cap is 4.5 times under it
whatever the grammar. (The first cap, `* 6`, was 4.4 times under on x64 but
only 3.8 on arm64; the headroom test caught it on the macOS runner.)

What to do:

- Bound the resource that runs out, not a proxy for it. A limit on a
  domain unit (rules, nodes, levels) is only a stack bound if each unit
  has a fixed stack cost; if the cost depends on input or configuration
  (here, how the grammar is written), count the frames themselves.
- Find the counting point from the call graph: a method that every
  recursive cycle passes through. Count on entry, give back on the single
  return, and have a refusal throw rather than return, so nothing needs
  unwinding on the error path.
- Measure headroom on adversarial inputs as well as the shipped ones:
  synthetic grammars that maximize frames per unit, each element kind at
  its widest frame, and every place (like left-recursion growth) that
  puts an extra frame on the descent path. Keep the widest in the test
  that re-measures headroom on every run.
