## 0.1.0

- Initial Dart lane of standalone `brainfuck` (`coding_adventures_brainfuck`,
  zero runtime dependencies, distinct from Route-A compiler identities):
  BF08-aligned `BrainfuckProgram.compile`, `BrainfuckInterpreter.run`, and
  `BrainfuckResult` with 30,000 wrapping 8-bit cells, free off-tape pointer
  movement vs cell-touch `TapeBoundsError` preserving `partialStdout`, raw byte
  I/O with EOF -> `0`, loop nesting cap `83`, exact 1-based `(line, column)`
  bracket refusals, and explicit step/output budgets.
- Standing Rule #20 compliance: centralized `constants.dart` (all numeric
  limits and command rune constants) and `messages.dart`, closed
  `sealed class BrainfuckError` with zero caller source or byte reflection.
- Verified against all 56 `brainfuck-interpreter-v1` conformance vectors,
  5-Class Security Showcase, 200-case PRNG property tests, and
  10,000-iteration fuzz loop.
