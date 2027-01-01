# `coding_adventures_brainfuck`

Pure, bounded, zero-dependency Brainfuck byte-tape interpreter for Dart aligned
with `code/specs/BF08-brainfuck-observable-behaviour.md`.

## API

- `BrainfuckProgram.compile(String source)` — prevalidates source length,
  loop nesting (`<= 83`), and bracket matching with exact 1-based
  `(line, column)` positions; builds a flat instruction array + jump table.
- `BrainfuckInterpreter.run(source, {input, maxSteps, maxOutputBytes})` —
  compiles and executes returning `BrainfuckResult(stdoutBytes, pointer, steps)`.
- `BrainfuckProgram.execute({input, maxSteps, maxOutputBytes})` — executes a
  compiled program against a fresh 30,000-byte tape.

## 5-Class Security Showcase

1. **Zero Ambient Authority (`capabilities: []`)**: Raw byte input/output lives
   strictly in caller-supplied `List<int>` / returned `Uint8List`.
2. **Input & Source Bounds (CWE-400)**: Enforces `maxSourceRunes = 1000000`,
   `maxLoopNesting = 83`, `defaultMaxSteps = 10000000` (`maxStepsLimit = 100000000`),
   `defaultMaxOutputBytes = 1048576` (`maxOutputBytesLimit = 16777216`), and
   `0 <= byte <= 255` validation on every input byte.
3. **Tape Isolation & BF08 Trap Semantics**: Moving `pointer` off-tape is
   allowed, but every cell touch (`+`, `-`, `.`, `,`, `[`, `]`) checks
   `0 <= pointer < 30000` and throws `TapeBoundsError` preserving emitted
   `partialStdout` bytes.
4. **Zero Payload Reflection (Standing Rule #20)**: Closed
   `sealed class BrainfuckError` emits static messages from `messages.dart`
   only — never echoing source text or raw byte values.
5. **Immutable Cross-Run Ownership**: Every `execute` allocates a fresh
   `Uint8List(tapeSize)` and copies `stdoutBytes` defensively so mutating
   caller buffers or results never affects subsequent runs.
