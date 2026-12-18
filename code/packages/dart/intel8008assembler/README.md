# coding_adventures_intel8008assembler (Dart)

Two-pass assembler for Intel 8008 assembly text.
The Dart lane of the Rust `intel-8008-assembler` crate: `assemble`
maps source text to raw binary bytes (or an [AssemblerError]),
mirroring the source crate byte for byte, including its error text.

```dart
import 'package:coding_adventures_intel8008assembler/intel8008assembler.dart';

final bytes = assemble('ORG 0x100\n_start: MVI B, 42\n  HLT\n');
print(bytes); // [0xFF x 256..., 0x06, 0x2A, 0xFF]
```

## API

- `assemble` / [Intel8008Assembler.assemble] assemble source text;
  [AssemblerError] carries the source's exact error string.
- Labels are case-sensitive; mnemonics, registers, and the `HI` /
  `LO` wrappers are case-insensitive; `$` is the current address.
- `ORG` pads forward with `0xFF`; a backward `ORG` only moves the
  address counter (the source documents truncation, but the code
  appends — the port mirrors the code).
- Duplicate labels keep the last address (no error); string
  case-folding, label characters, and error quoting follow the
  source crate's Unicode tables exactly (see
  `lib/src/_unicode_tables.dart`).
- Numeric literals above the 63-bit signed range fail loud as
  invalid literals (fail-loud representability policy): the source
  crate parses up to 2^64-1 before range-checking, which Dart's
  signed 64-bit `int` cannot represent.
- Resource note: one forward `ORG` pads up to 16,383 bytes and a
  backward `ORG` rewinds without truncating, so hostile sources
  with alternating `ORG` directives emit ~16 KB per cycle (~1000x
  the source bytes, linear in input). This mirrors the source
  crate; cap untrusted input length before calling.
