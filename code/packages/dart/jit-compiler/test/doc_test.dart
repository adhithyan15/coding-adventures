/// Documentation tests for `coding_adventures_jit_compiler`:
/// the README snippet, exactly as written.
library;

import 'package:coding_adventures_jit_compiler/jit_compiler.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final jit = JitCompiler(
        JitCompilerConfig(
          target: TargetIsa.riscV,
          hotThreshold: BigInt.from(3),
        ),
      );

      final turnedHot = jit.observeExecution(BigInt.from(24));
      final profile = jit.profile(BigInt.from(24));
      expect(turnedHot, isFalse);
      expect(profile!.executionCount, BigInt.one);
    });
  });
}
