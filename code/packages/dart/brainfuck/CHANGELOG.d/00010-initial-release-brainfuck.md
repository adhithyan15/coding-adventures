## 0.1.0

- Initial Dart lane of the brainfuck identity: grammar-driven lexer and
  parser over the in-lane engines, the source-to-bytecode translator,
  and the BrainfuckVM tape machine over the in-lane virtual-machine.
- Tests mirror the reference suite (all 64 tests, including Hello World
  and the depth-guard test) and add seeded property tests plus hostile
  fuzz campaigns; 100% line and function coverage.
