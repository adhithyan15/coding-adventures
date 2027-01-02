# brainfuck (Kotlin)

Pure, bounded, encapsulated Kotlin (JVM 21) Brainfuck interpreter conforming
to all 56 vectors in
`code/specs/fixtures/brainfuck-interpreter-v1/cases.json` (BF08 + budget
conformance), zero runtime dependencies, `capabilities: []`.

## 5-Class Security Showcase

1. **CWE-20 (Null & Unicode Prevalidation)**: `null` `source` or `input`
   throws `InvalidInputException` (never raw `NullPointerException`). Source
   scanning iterates by Unicode code points (`codePointAt`/`charCount`) for
   accurate `MAX_SOURCE_RUNES` (`1,000,000`) and 1-based `(line, column)`.
2. **CWE-125 (Encapsulated Jump Tables & Tape Bounds)**: Compiled `commands`
   and `jumps` stay strictly `private` inside `BrainfuckProgram`. Pointer
   movement (`>`, `<`) may travel off-tape freely; any cell touch (`+`, `-`,
   `.`, `,`, `[`, `]`) outside `0..29999` throws `TapeBoundsException`
   preserving emitted `partialStdout`.
3. **CWE-400 (Resource Ceilings)**: Enforces `MAX_LOOP_NESTING = 83`
   (`84`th `[` refused), `MAX_SOURCE_RUNES = 1,000,000`,
   `1 <= maxSteps <= 100,000,000`, and `0 <= maxOutputBytes <= 16,777,216`.
4. **CWE-374 (Defensive Copying)**: `input`, `BrainfuckResult.stdoutBytes()`,
   and trap `partialStdout()` are defensively copied on construction and read.
5. **CWE-209 (Information Disclosure)**: Closed `sealed`
   `BrainfuckException` hierarchy with 8 subclasses emitting static
   payload-blind diagnostic strings (coordinates stored as numeric fields).

## Verification

- All 56 `brainfuck-interpreter-v1` vectors via `StrictJson`
- 5-Class Security Showcase unit tests
- 200-case `SplitMix64` property tests + 10,000-iteration fuzz loop
- `gradle test check` with `allWarningsAsErrors = true` and JaCoCo line coverage >= 95%
