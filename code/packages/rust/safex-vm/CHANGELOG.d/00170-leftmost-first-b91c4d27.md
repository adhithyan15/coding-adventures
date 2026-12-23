### Added

- The `leftmost-first` match policy, for ordered token tables and the regex
  front end. It needs `ambiguity: report` (`SFX-IR-007` otherwise); the
  ambiguity check does not run and `ambiguity_analysis()` is
  `AmbiguityAnalysis::NotApplicable`. The default stays leftmost-longest with
  `ambiguity: reject`.
- Under it, unbounded repetitions are laid out as the `regex` crate lays them
  out, so empty rounds give the same priority; literal branches are not merged
  into a trie; the dead-state memo stays on.
- Tests: matches and captures against the `regex` crate (30,000 seeded
  patterns, four texts each) with a leftmost-longest negative control, and the
  memo on and off.

Lazy repetition is still refused.
