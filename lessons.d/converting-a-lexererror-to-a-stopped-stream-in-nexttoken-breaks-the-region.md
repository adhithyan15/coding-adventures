---
category: TypeScript / JavaScript
---

# Converting a LexerError to a stopped stream in nextToken breaks the region-cap contract: the F10 regions test expects pullAll to throw Too many nested regions, so a security review suggestion that contradicts an existing test on main must yield to the test

What went wrong: while resolving the #21936 merge conflict in `grammar-lexer.ts`, a security review (Low) suggested converting a region-cap `LexerError` from `_applyTransitions` inside `nextToken()` into the stopped-at-LEX_ERROR stream state. That contradicts main's tested contract: `grammar-lexer-regions.test.ts` ("refuses frame 257 with a LexerError") expects `pullAll` to throw `Too many nested regions`. CI failed exactly at that expectation.

The fix: revert the conversion; `_applyTransitions(token)` in `nextToken()` propagates the `LexerError`, as on main.

What to do differently: a review suggestion that contradicts an existing test on the base branch yields to the test. Before adopting a review fix, search the base branch's tests for the behavior being changed and run them; the test suite encodes the contract, the review is advisory.
