- Added `HTML_SCRIPT_TOKENIZER_STATES` and `HtmlTokenizerState::is_script_substate()`
  so parser/conformance adapters can enumerate and validate every supported
  script entry state without duplicating lexer internals.
