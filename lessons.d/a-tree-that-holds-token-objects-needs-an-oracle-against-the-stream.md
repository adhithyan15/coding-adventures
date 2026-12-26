---
category: Testing & coverage
---

# A tree that holds token objects needs an oracle against the stream the parse kept

The Go port's random relex oracles check that a successful lazy parse's
leaves spell the source and that every node derives from its rule. Go's flat
tree refers to tokens by index, so a stale memo entry or left-recursion seed
replayed over re-read tokens shows the NEW token and fails derivability.

The Python port's trees hold `Token` objects. A replayed entry carries the
Token objects of the reading it was built from: same text, same column,
another type. With the stale-seed check deliberately removed, `yzzzz` on the
seed regression grammar parsed to a tree with a `Z` leaf where the stream the
parse kept had a `Q`. It spelled the source and every node was derivable from
its own (old) tokens, so both oracles passed and the negative control for the
stale-seed guard stayed green.

Fix: a third oracle, applied to every successful parse in the random tests:
the leaves, types included, must equal the parser's final token buffer (the
one reading the parse settled on). With it, removing the stale-seed check
fails the regression test.

When porting an oracle, check what it actually observes in the new
representation. An oracle that worked because of an indirection (indexes into
a shared buffer) can go blind when the port stores values instead.
