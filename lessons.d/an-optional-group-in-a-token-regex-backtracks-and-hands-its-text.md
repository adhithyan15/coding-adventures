---
category: Compiler / VM / language pipeline
---

# An optional group in a token regex backtracks and hands its text to the required part after it

css.tokens had one DIMENSION pattern, `number (exponent)? unit+`. For `1e308`
the engine matched the exponent, found no unit, backtracked, skipped the
exponent and read `e` as the unit. No pattern was wrong on its own; NUMBER,
listed later, never got the chance.

When a token format has no lookahead, try the longer form (here: with exponent)
as its own, earlier patterns, one per token kind, and test every kind with the
optional part present and absent.
