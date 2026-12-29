---
category: Testing & coverage
---

# Raw quoted backslashes remain literal bytes in choice fixtures

A quoted-punctuation fixture intended two one-byte arms but wrote two backslashes in a raw single-quoted arm. The frontend correctly refused unequal byte widths. Use cooked double-quoted escaping when one backslash is intended, and keep the two-byte raw spelling as an explicit refusal control. Host-language raw strings and foreign-language raw strings are separate encoding layers; inspect the actual source bytes before assigning an expected width.
