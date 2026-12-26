### Bug fixes

- `GrammarParser::new` takes `Vec<Token>` and `ParserGrammar` by value (not by reference).
  Fixed incorrect `&tokens` and `&grammar` borrows in `parse_style()`.
- `TokenType::Lbrace` → `TokenType::LBrace` (correct capitalisation in test assertion).
