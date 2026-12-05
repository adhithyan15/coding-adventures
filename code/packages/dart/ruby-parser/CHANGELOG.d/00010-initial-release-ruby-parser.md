## 0.1.0

- Initial Dart lane of the ruby-parser identity: the legacy
  frontend (`parseRuby`, `try/createRubyParser` over the
  hand-written lexer at era 3.0) plus the LANG84 release frontend
  (`tokenizeRubyAt`/`parseRubyAt`/`resolveRubyRelease` with C5
  budgets) over compiled `ruby.grammar` tables (legacy 82 rules +
  2 class tables + 1189-row inventory).
- Tests mirror the reference suite (all 316 unit tests, all 39
  integration tests over vendored Ripper fixtures/CVS/pairs),
  plus 7 seeded property tests over the in-lane `pbt` package and
  a 2,000-iteration hostile fuzz campaign over the in-lane `fuzz`
  package; 726-vector Rust-vs-Dart AST differential clean.
- Engine gaps closed along the way (separate commits):
  `Token.effectiveTypeName`, LANG84 E1 definition-guard parsing +
  enforcement, Rust identity-escape normalization, and
  `type_name` matching with NAME tightening + String exclusion in
  `Literal` matching.
