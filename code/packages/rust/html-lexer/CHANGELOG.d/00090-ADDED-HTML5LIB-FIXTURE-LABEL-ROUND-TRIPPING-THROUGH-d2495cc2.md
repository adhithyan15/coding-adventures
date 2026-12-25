- Added html5lib fixture-label round-tripping through
  `HtmlTokenizerState::as_html5lib_state` and
  `HtmlTokenizerState::from_html5lib_state`, plus centralized
  `requires_last_start_tag` validation for conformance importers.
