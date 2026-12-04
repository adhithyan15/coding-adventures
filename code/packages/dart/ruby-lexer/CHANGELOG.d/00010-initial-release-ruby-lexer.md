## 0.1.0

- Initial Dart lane of the ruby-lexer identity: the TOML-driven
  `RubyLexer` (`tokenizeRuby`, `tokenizeRubyForVersion`,
  `tokenizeRubyWithOracle`, `tokenizeRubyDiag`) with the full Phase 4
  fusion pipeline (radix/float/range/right-shift/compound-assign,
  modifier re-tagging, era-gated lambda/safe-nav/suffix/endless-range/
  numbered-param, statement ends), heredocs (`<<`, `<<-`, `<<~`),
  regex-vs-division oracle wiring, percent literals, backticks,
  `__END__` handling, and the 1 MiB source budget — plus the LANG84
  per-release token tables.
- Tests mirror the reference suite (all 186 unit tests, the 6
  differential tests against a ported pre-#18814 reference pipeline
  over vendored literals/corpus/soups, all 17 linear-time tests, and
  the lex-state/machine/oracle units), plus error/edge mirrors, 9
  seeded property tests over the in-lane `pbt` package, and a
  2,000-iteration hostile fuzz campaign over the in-lane `fuzz`
  package; 97% line coverage with machine-checked proofs on the
  unreachable defensive arms.
