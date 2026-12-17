# Changelog

- 0.1.0: Added shared token and AST JSON serialization helpers for WASM wrappers.
- Unreleased: `ast_to_json` takes the node's fields with `std::mem::take`
  because `parser::grammar_parser::GrammarASTNode` now implements `Drop`
  (iterative, for deep-tree safety). No behaviour change.
