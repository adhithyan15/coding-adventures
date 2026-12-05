## 0.1.0

- Initial Dart lane of the prolog-parser identity: ISO Prolog parsing
  over the compiled `iso.grammar` tables (`lib/src/_grammar.dart`,
  generated with the in-lane emitter) with AST lowering to
  `logic-core` terms and clause/query collection.
- Tests mirror the reference suite (all 13 tests) and add seeded
  property tests plus a hostile fuzz campaign; 100% line and function
  coverage.
