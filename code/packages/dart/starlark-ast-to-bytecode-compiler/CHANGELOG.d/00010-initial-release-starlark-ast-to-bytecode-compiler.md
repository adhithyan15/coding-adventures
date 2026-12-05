## 0.1.0

- Initial Dart lane of the starlark-ast-to-bytecode-compiler identity:
  all Starlark grammar rule handlers over the in-lane GenericCompiler.
- Tests mirror the reference suite (all 96 tests) and add seeded
  property tests plus a hostile fuzz campaign; 100% line and function
  coverage.
