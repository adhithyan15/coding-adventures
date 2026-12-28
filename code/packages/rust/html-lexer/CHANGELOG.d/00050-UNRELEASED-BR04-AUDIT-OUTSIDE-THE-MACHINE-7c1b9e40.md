## Unreleased BR04 audit of the lexer outside its state machine

### Changed

- **BR04 audit (#22452).** `src/generated_html_skeleton.rs` had drifted from
  `html-skeleton.lexer.states.toml`: the hand-copied module declared an
  alphabet the TOML lacked, so the TOML alone did not build a machine. The
  TOML now declares it, the module is compiler output, and
  `generated_source_test` checks the pair. Added the upstream html5lib tokenizer
  suite with a shrink-only expected-failure list (269 of 7,042 runs), a
  CWE-labelled hostile corpus, and tests pinning README claims. README
  corrected: NULL is passed through in the data state; raw-text switching and
  the known conformance gaps are now stated.
  The gates are tight: each listed failure records its kind (and, for wrong
  tokens, a fingerprint of them), the list's length must equal its constant,
  growth is checked on counted work for 4x inputs rather than timed, and
  regenerating generated code needs `HTML_LEXER_REGENERATE=1` outside CI.
