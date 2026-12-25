- Added `HTML_TOKENIZER_STATES`, `HTML_FRAGMENT_TOKENIZER_STATES`, and
  `HtmlTokenizerState::is_fragment_state()` so parser and fixture importers can
  enumerate the full typed tokenizer-context surface without copying state
  lists out of the lexer crate.
