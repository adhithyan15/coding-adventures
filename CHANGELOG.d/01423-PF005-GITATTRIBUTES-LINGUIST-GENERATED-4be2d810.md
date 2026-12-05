### PF-005: mark generated content `linguist-generated`

- Root `.gitattributes` now marks loop-state snapshots, compiled grammar modules
  (`_token_grammar.*`, `_parser_grammar.*`, `_lexer_grammar.*`), every
  `generated/` directory, generated human-language hash ledgers, `expected/parse.txt`
  and lockfiles as `linguist-generated=true`, so GitHub language statistics and
  diffs reflect source. Existing eol and whitespace settings are unchanged.
