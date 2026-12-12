---
category: Testing & coverage
---

# Bind fault support must be tested before proposing a generator extension

A source review found that `flip-result-bit`'s applicability check mentioned
fixed-width integers and appeared to reject `Option<U16>`. The full type
normalization peels `Option` to its payload before that check, and the emitted
fault adapter already recurses through `Some`. The unchanged generator accepted
and ran a real `called_capability(Op) -> Option<u16>` binding. Before proposing
a generator gap, trace type normalization, applicability, generated adapter,
and run a minimal binding through generation and the actual subject test. A
single match arm is not the whole support contract.
