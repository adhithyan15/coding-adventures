---
category: Testing & coverage
---

# A memo-wiping oracle is only sound when every memo entry is a function of the input tokens

The Go F12 parser tests compare precise memo invalidation with a test knob
that wipes the whole packrat memo on every re-read ("a memo is only a cache,
so the tree must not change"). A random-grammar search for a negative-control
witness found "failures" that turned out to have nothing to do with the
mutated guard: every one had indirect left recursion (`a = b X`, `b = a B`).
An entry for `b` built inside `a`'s growth saw `a`'s in-progress seed, so it
depends on when it was computed, not only on the tokens; dropping it changes
the result even in a correct engine.

Before trusting a mismatch against such an oracle, re-run the same input on
the unmutated code, and write a hand-designed witness for the guard (the Go
`noteHit` control is caught by `TestRelexAMemoHitRaisesTheCallersExaminedMark`).

But do not drop those grammars from random testing: that is where the real
bug was. Having excused indirect left recursion from the memo oracle, the
port ran no oracle on it at all, and the security review then found the
precise memo accepting non-derivable trees there (a stale entry built on a
growing seed). The oracles that do not depend on memo semantics (the tree
spells the source; every node derives from its rule) stay sound for every
grammar. Run them on exactly the grammars the other oracle cannot cover:
`TestRelexIndirectLeftRecursionKeepsEveryTreeDerivable` found a second
stale-seed path within seconds of being written.
