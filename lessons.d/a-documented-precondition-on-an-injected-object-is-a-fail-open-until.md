---
category: Security boundaries
---

# A documented precondition on an injected object is a fail-open until the constructor checks it

`GrammarParser.with_lexer(lexer, grammar)` (Python F12, #21952) said in its
docstring that the lexer "must be at the start of its input and used by
nothing else", as the Go port does. Nothing checked it. A first lazy parse
of `"evil admin 42 ok"` failed and left the lexer part-way; a second parser
given the same lexer returned a successful tree for `42 ok`. A parse that
succeeds on a suffix is exactly the kind of answer a caller trusts.

The fix: the token source's constructor reads the lexer's offset and
refuses anything but 0, then claims the lexer (in a weak, identity-keyed
table, so the source never writes onto an object it was lent) and refuses
a second claim, both with a typed `LexerInUseError` before anything is
lexed. Check the offset before taking the claim, so a refused lexer is not
burned. Whenever an injected collaborator carries a "must be fresh / used
by nothing else" precondition, enforce it at construction and test each
guard alone (advanced but unclaimed; claimed but rewound to the start).
