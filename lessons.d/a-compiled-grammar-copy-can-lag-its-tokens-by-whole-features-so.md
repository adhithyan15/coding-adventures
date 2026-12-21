---
category: Compiler / VM / language pipeline
---

# A compiled grammar copy can lag its .tokens by whole features, so regenerating it can switch on behavior and bugs the port never ran

**What happened.** #21923 added two transitions to es2015–es2025.tokens. The
compiled copies of those grammars were far behind the sources, by different
amounts in each language:

- TypeScript `_grammar_es20xx.ts` predated the compiler emitting
  `startMode`/`transitions`, so that lexer had never applied the F10 modes.
  Regenerating switched them on. Regenerating from the *pre-fix* sources
  would have made `` `${ `` + n braces quadratic in a port that had been
  linear.
- Go `grammar_data.go` had modes for es2025 only. A full regeneration was
  impossible: the sources now use `\u2028`, which Go's `regexp` rejects, so
  the generator refuses without `--force` and the lexer fails at run time
  with it.
- Lua and Perl copies lag too, and full regeneration brings the same
  `\u2028` patterns. Perl reads `\u` in a character class as a literal `u`,
  so `[^\n\r\u2028]` stops at the digit `2`.
- Rust and Ruby were exact: regenerating from the old sources reproduced
  the committed files byte for byte.

**Do differently.**
- Before regenerating, regenerate from the *unchanged* sources and diff.
  That shows how much of the result is your change and how much is old
  drift.
- When the drift switches on a feature (modes, groups), test the port for
  the feature's known failure modes, not just its own tests.
- Check that every pattern in the output is valid for the port's regex
  engine. The source's dialect is not guaranteed to be.
- Isolate your change's effect: dump token streams for a corpus with the
  copy regenerated from the old and the new source. Identical streams show
  your change alone is safe even when the full diff is large.
