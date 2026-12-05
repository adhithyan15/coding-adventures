## 0.1.0

- Initial Dart lane of the bytecode-compiler identity: the generic
  pluggable AST-to-bytecode compiler (rule dispatch, emission, jump
  patching, constants, names, scopes) over the in-lane virtual-machine.
- Tests mirror the reference suite (all 14 tests, including the
  compile-then-execute integration test) and add seeded property tests
  plus a hostile fuzz campaign; 100% line and function coverage.
