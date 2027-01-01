## 0.1.0

- Initial Kotlin lane of standalone `brainfuck` interpreter conforming to all
  56 `brainfuck-interpreter-v1` (BF08 + budget) vectors, zero runtime
  dependencies, `capabilities: []`.
- Standing Rule #20 compliance: centralized `Constants` and `Messages`, closed
  `sealed` 8-variant `BrainfuckException` hierarchy with defensively copied
  `partialStdout`, encapsulated `private` jump tables in `BrainfuckProgram`,
  Unicode code-point `(line, column)` & rune-count validation, and strict
  step/output/nesting/source budgets.
- Verified with 5-Class Security Showcase, 200-case `SplitMix64` property tests,
  10,000-iteration fuzz loop, and >= 95% JaCoCo line coverage.
