# coding_adventures_jit_compiler

A Dart port of the `jit-compiler` Rust crate: a
threshold-based JIT profiler and block registry shell. It
records hot-path executions, reports threshold crossings,
registers shell native blocks, and deoptimizes them — without
lowering bytecode to machine code.

```dart
import 'package:coding_adventures_jit_compiler/jit_compiler.dart';

final jit = JitCompiler(
  JitCompilerConfig(target: TargetIsa.riscV, hotThreshold: BigInt.from(3)),
);

final turnedHot = jit.observeExecution(BigInt.from(24));
final profile = jit.profile(BigInt.from(24));
```

Counts, thresholds, and offsets are `BigInt` (the reference
uses `u64`/`usize`), wrapping modulo 2^64 exactly like the
reference release build. Thresholds outside `1..2^64 - 1` and
offsets outside `0..2^64 - 1` throw an `ArgumentError`.
Returned blocks are snapshots; installed assumption lists are
copied.
