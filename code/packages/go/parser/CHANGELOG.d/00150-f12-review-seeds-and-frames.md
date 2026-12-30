# F12 security review: growing seeds and the lazy frame budget

Two findings of the security review of the Go F12 port, fixed before it
merged.

## Fixed (MEDIUM): a stale tree over re-read tokens, through left recursion

A memo hit on the seed of a left-recursive rule that is still growing did
not raise the caller's "examined" mark (only hits on finished entries did).
A rule first computed inside the growth, as a hit on the seed, was filed
with a mark as low as its own start, survived a later re-read of a token
inside the seed, and was replayed with a tree over the re-read tokens. On
`r = & ( r ) b W | s ; s = a V | Y Q ; a = & ( a ) b X | Y Z ; b = a ;`
the input `yzw` was accepted as `r(b(a(Y, Q)), W)`, which `a` cannot derive.

- `markSeed`: before each growth attempt the seed's mark (how far it
  looked) is recorded; `noteHit` raises the caller's mark to it, as the
  TypeScript port does for in-progress entries.
- `staleSeed`: a growth attempt that re-reads a token inside its own seed
  (through another growing rule) and then hits that seed would get the
  same kind of mixed tree. The seed cannot be recomputed in place, so such
  a hit fails, as a hit before the first seed does. Found by the new random
  test below after the first fix.
- Tests: `TestRelexAHitOnAGrowingSeedIsInvalidatedByAReReadInsideIt` (the
  review's reproduction, with derivability and agreement with the
  conservative memo), `TestRelexAStaleSeedIsNotReplayedOverItsReReadTokens`,
  and `TestRelexIndirectLeftRecursionKeepsEveryTreeDerivable`: 3,000 random
  grammars with indirect left recursion and lookahead-gated first calls,
  30 inputs each, checked for spelling and derivability. Negative controls
  (the seed mark, the raise in `noteHit`, the stale check, the call) each
  make these fail.

## Fixed (LOW): the frame budget under-counted lazy parses

A lazy parse goes through `match` → `matchLazy` → `match` at every element
and adds `parseRuleBodyLazy` to every rule, so at `HardMaxFrames` it needed
a 128 MB stack where a token-slice parse fits 64 MB. A lazy rule level is
now charged `2 × weight + 1` frames. The one visible difference from a
token-slice parse: input nested deeply enough to reach the budget is
refused at about half the depth (the differential test's corpora come
nowhere near it).

- `TestRelexLazyParseAtTheFrameBudgetFitsA64MBStack` runs the worst case
  (a 50-group-deep rule, 1,000,000 nested brackets, no depth limit) for
  both paths in a child process under `debug.SetMaxStack(64 << 20)`;
  `TestRelexLazyRuleLevelsAreChargedMoreFrames` checks the charge directly.
  Without the charge both fail (the lazy child dies of a stack overflow).
