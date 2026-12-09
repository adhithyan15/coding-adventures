/// Behavioral mirrors of the Rust `jit-compiler` test suite:
/// the four `#[test]`s in the `#[cfg(test)]` module of `src/lib.rs`.
library;

import 'package:coding_adventures_jit_compiler/jit_compiler.dart';
import 'package:test/test.dart';

BigInt _b(int v) => BigInt.from(v);

void main() {
  group('mirrors', () {
    test('path becomes hot exactly at threshold', () {
      final jit = JitCompiler(
        JitCompilerConfig(target: TargetIsa.riscV, hotThreshold: _b(3)),
      );

      expect(jit.observeExecution(_b(24)), isFalse);
      expect(jit.observeExecution(_b(24)), isFalse);
      expect(jit.observeExecution(_b(24)), isTrue);
      expect(jit.observeExecution(_b(24)), isFalse);
    });

    test('profile reports execution count and hotness', () {
      final jit = JitCompiler(
        JitCompilerConfig(target: TargetIsa.arm, hotThreshold: _b(2)),
      );

      jit.observeExecution(_b(8));
      final profile = jit.profile(_b(8))!;
      expect(profile.executionCount, _b(1));
      expect(profile.isHot, isFalse);

      jit.observeExecution(_b(8));
      final hotProfile = jit.profile(_b(8))!;
      expect(hotProfile.executionCount, _b(2));
      expect(hotProfile.isHot, isTrue);
    });

    test('shell block installation uses configured target', () {
      final jit = JitCompiler(
        JitCompilerConfig(target: TargetIsa.x86, hotThreshold: _b(5)),
      );

      final block = jit.installShellBlock(_b(32), ['locals stay integers']);
      expect(block.bytecodeOffset, _b(32));
      expect(block.target, TargetIsa.x86);
      expect(block.machineCode, isEmpty);
      expect(block.assumptions.length, 1);
      expect(jit.hasNativeBlock(_b(32)), isTrue);
    });

    test('deoptimize removes native block', () {
      final jit = JitCompiler(
        JitCompilerConfig(target: TargetIsa.riscV, hotThreshold: _b(10)),
      );
      jit.installShellBlock(_b(99), ['shape stays stable']);

      final block = jit.deoptimize(_b(99))!;
      expect(block.bytecodeOffset, _b(99));
      expect(jit.hasNativeBlock(_b(99)), isFalse);
      expect(jit.deoptimize(_b(99)), isNull);
    });
  });
}
