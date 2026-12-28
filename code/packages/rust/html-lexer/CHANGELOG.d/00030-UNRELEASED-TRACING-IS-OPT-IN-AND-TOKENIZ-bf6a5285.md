## Unreleased tracing is opt-in and tokenizing is linear

### Changed

- `HtmlLexer` no longer records a trace unless asked with `with_trace`
  (CWE-770, #23015), and tokenizes 36 to 105 times faster on whole pages through the compiled
  `state-machine-tokenizer` runtime (#23619). Tokens, positions and
  diagnostics are unchanged; `tests/differential_test.rs` compares both
  runtimes over the fixture corpus and generated inputs.

