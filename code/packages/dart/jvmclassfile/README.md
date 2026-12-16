# coding_adventures_jvmclassfile (Dart)

Minimal JVM class-file parser and one-method class builder.
The Dart lane of the Rust `jvm-class-file` crate: parses a
deliberately small subset of the class-file format and builds
minimal one-method classes for tests and bootstrap tooling.

```dart
import 'package:coding_adventures_jvmclassfile/jvmclassfile.dart';

final bytes = buildMinimalClassFile(const BuildMinimalClassFileParams(
  className: 'demo/Example',
  methodName: 'main',
  descriptor: '()V',
  code: [0xB1],
  maxLocals: 1,
));
final parsed = parseClassFile(bytes);
print(parsed.thisClassName);
```

## API

- [parseClassFile] parses bytes into a [JvmClassFile]; the parser
  is conservative — anything it does not understand is a
  [ClassFileFormatError], never a guess.
- [buildMinimalClassFile] builds a minimal class from
  [BuildMinimalClassFileParams] (sane `Default`-mirroring values).
- [ClassFileFormatError] is the single error type; its message
  carries the source text verbatim.
- Values the source types as `u16`/`i32` (versions, flags,
  integer constants) are [int]s; out-of-range values throw
  [RangeError] before any domain check (fail-loud policy).
