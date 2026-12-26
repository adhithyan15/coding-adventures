---
category: Security boundaries
---

# Work a budget does not charge must not grow with what the grammar declares

The Python F12 lazy parser (#21952) charged every step that grows with the
*input* to its work budget, and the tests checked that. What it did not
charge was the per-token check "may this token be re-read?", because that
was assumed to be constant. It was a scan over every `from` kind in the
grammar's `relex:` section (`any(token_has_type(t, k) for k in kinds)`),
and each mismatch scanned the target's alternatives the same way. The
.grammar file is also input: its caps (4096 rules x 64 sources) allowed
262,144 kinds, and the security review measured about 60 ms per token at
1024 rules, with the budget's counters still at zero.

The fix was to make the uncharged steps O(1) whatever the grammar says (a
frozenset of kinds, a `target -> {from: mode}` dict) and to cap the
product the per-item caps allowed (`MAX_RELEX_PAIRS`). When a work budget
exists, list what it does *not* charge and check each item is constant in
both the input and every size the grammar or configuration controls. When
caps multiply (rules x sources per rule), cap the product too. Test the
cost by counting operations (a counting `str` subclass as the token type),
not by timing, and assert the count is equal at the smallest and largest
table.
