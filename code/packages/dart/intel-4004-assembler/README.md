# coding_adventures_intel_4004_assembler

A Dart port of the `intel-4004-assembler` Rust crate: a two-pass
assembler for Intel 4004 assembly. Mnemonics, labels, `ORG`, and
the page-checked `JCN` behave exactly as the reference, including
byte-level error texts.

```dart
import 'package:coding_adventures_intel_4004_assembler/intel_4004_assembler.dart';

final binary = assemble('ORG 0x000\nLDM 5\nXCH R2\nHLT\n');
// [0xD5, 0xB2, 0x01]
```

Failures throw [AssemblerError], whose message is the reference's
exact text (`toString`) and whose [AssemblerError.debugName] is its
`Debug` spelling. Two passes run over the same lexed lines: pass 1
records labels and validates sizes, pass 2 emits bytes.

Porting notes:

- Whitespace follows Rust's `char::is_whitespace` exactly (25
  scalars, probed), not Dart's `trim`, which strips U+FEFF and
  misses U+0085.
- Mnemonics uppercase through Rust's nine 1-to-N expansions
  (sharp-s, ligatures, precomposed-n) before Dart's casing, and
  the operand slice is byte-exact. Inputs whose uppercased
  mnemonic would split a character or overrun the line panic the
  reference; the port throws [StateError] on exactly those.
- Release-mode `u8` wrapping (register pairs above 127), nibble
  truncation, duplicate-label last-wins, first-operand-wins `ORG`,
  and every error-precedence order are transcribed rung-for-rung.
