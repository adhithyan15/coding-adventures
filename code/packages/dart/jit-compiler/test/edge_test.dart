/// Edge-case, contract, and boundary tests for `jit-compiler`.
library;

import 'package:coding_adventures_jit_compiler/jit_compiler.dart';
import 'package:test/test.dart';

BigInt _b(int v) => BigInt.from(v);
BigInt get _max64 => (BigInt.one << 64) - BigInt.one;

JitCompiler _jit({TargetIsa target = TargetIsa.riscV, int threshold = 3}) =>
    JitCompiler(
      JitCompilerConfig(target: target, hotThreshold: _b(threshold)),
    );

void main() {
  group('config validation', () {
    test('zero threshold rejected', () {
      expect(
        () => JitCompilerConfig(
          target: TargetIsa.arm,
          hotThreshold: BigInt.zero,
        ),
        throwsArgumentError,
      );
    });

    test('negative threshold rejected', () {
      expect(
        () => JitCompilerConfig(
          target: TargetIsa.arm,
          hotThreshold: BigInt.from(-1),
        ),
        throwsArgumentError,
      );
    });

    test('threshold above u64 rejected', () {
      expect(
        () => JitCompilerConfig(
          target: TargetIsa.arm,
          hotThreshold: _max64 + BigInt.one,
        ),
        throwsArgumentError,
      );
    });

    test('threshold band edges accepted', () {
      final lo = JitCompilerConfig(
        target: TargetIsa.arm,
        hotThreshold: BigInt.one,
      );
      expect(
        lo.toString(),
        'JitCompilerConfig { hot_threshold: 1, target: Arm }',
      );
      final hi = JitCompilerConfig(target: TargetIsa.arm, hotThreshold: _max64);
      expect(
        hi.toString(),
        'JitCompilerConfig { hot_threshold: 18446744073709551615, '
        'target: Arm }',
      );
    });

    test('threshold 1 turns hot on first observation', () {
      final jit = JitCompiler(
        JitCompilerConfig(target: TargetIsa.arm, hotThreshold: BigInt.one),
      );
      expect(jit.observeExecution(_b(0)), isTrue);
      expect(jit.observeExecution(_b(0)), isFalse);
    });

    test('huge threshold never turns hot', () {
      final jit = JitCompiler(
        JitCompilerConfig(target: TargetIsa.arm, hotThreshold: _max64),
      );
      for (var i = 0; i < 10; i++) {
        expect(jit.observeExecution(_b(7)), isFalse);
      }
      expect(jit.profile(_b(7))!.isHot, isFalse);
    });
  });

  group('offset validation', () {
    test('every method rejects out-of-band offsets', () {
      final jit = _jit();
      final bad = [BigInt.from(-1), _max64 + BigInt.one];
      for (final off in bad) {
        expect(() => jit.observeExecution(off), throwsArgumentError);
        expect(() => jit.profile(off), throwsArgumentError);
        expect(() => jit.installShellBlock(off, []), throwsArgumentError);
        expect(() => jit.hasNativeBlock(off), throwsArgumentError);
        expect(() => jit.nativeBlock(off), throwsArgumentError);
        expect(() => jit.deoptimize(off), throwsArgumentError);
      }
    });

    test('band-edge offsets work everywhere', () {
      final jit = _jit();
      for (final off in [BigInt.zero, _max64]) {
        expect(jit.observeExecution(off), isFalse);
        expect(jit.profile(off)!.executionCount, BigInt.one);
        jit.installShellBlock(off, ['a']);
        expect(jit.hasNativeBlock(off), isTrue);
        expect(jit.nativeBlock(off)!.bytecodeOffset, off);
        expect(jit.deoptimize(off)!.bytecodeOffset, off);
        expect(jit.hasNativeBlock(off), isFalse);
      }
    });
  });

  group('debug spellings', () {
    test('TargetIsa spellings', () {
      expect(TargetIsa.riscV.toString(), 'RiscV');
      expect(TargetIsa.arm.toString(), 'Arm');
      expect(TargetIsa.x86.toString(), 'X86');
    });

    test('full compiler debug is pinned bytewise', () {
      final jit = JitCompiler(
        JitCompilerConfig(target: TargetIsa.x86, hotThreshold: _b(5)),
      );
      expect(
        jit.toString(),
        'JitCompiler { config: JitCompilerConfig { hot_threshold: 5, '
        'target: X86 }, execution_counts: {}, native_blocks: {} }',
      );
      jit.observeExecution(_b(24));
      jit.observeExecution(_b(8));
      jit.observeExecution(_b(8));
      jit.installShellBlock(_b(32), ['a"b', 'x']);
      expect(
        jit.toString(),
        'JitCompiler { config: JitCompilerConfig { hot_threshold: 5, '
        'target: X86 }, execution_counts: {8: 2, 24: 1}, '
        'native_blocks: {32: NativeBlock { bytecode_offset: 32, target: X86, '
        'machine_code: [], assumptions: ["a\\"b", "x"] }} }',
      );
    });

    test('assumption escapes are pinned bytewise', () {
      final jit = _jit();
      final block = jit.installShellBlock(_b(1), [
        't\r\t\x00\x07\x1f\x7f\x80\x9f',
        'mix\u{a0}\u{2028}\u{2603}',
      ]);
      expect(
        block.toString(),
        'NativeBlock { bytecode_offset: 1, target: RiscV, machine_code: [], '
        'assumptions: ["t\\r\\t\\0\\u{7}\\u{1f}\\u{7f}\\u{80}\\u{9f}", '
        '"mix\\u{a0}\\u{2028}\u{2603}"] }',
      );
    });

    test('block with machine code renders bytes', () {
      final block = NativeBlock(
        bytecodeOffset: _b(1),
        target: TargetIsa.arm,
        machineCode: [1, 2, 255],
        assumptions: const [],
      );
      expect(
        block.toString(),
        'NativeBlock { bytecode_offset: 1, target: Arm, '
        'machine_code: [1, 2, 255], assumptions: [] }',
      );
    });

    test('profile debug is pinned bytewise', () {
      expect(
        HotPathProfile(
          bytecodeOffset: _b(8),
          executionCount: _b(1),
          isHot: false,
        ).toString(),
        'HotPathProfile { bytecode_offset: 8, execution_count: 1, '
        'is_hot: false }',
      );
      expect(
        HotPathProfile(
          bytecodeOffset: _max64,
          executionCount: _max64,
          isHot: true,
        ).toString(),
        'HotPathProfile { bytecode_offset: 18446744073709551615, '
        'execution_count: 18446744073709551615, is_hot: true }',
      );
    });
  });

  group('registry semantics', () {
    test('install overwrites', () {
      final jit = _jit();
      jit.installShellBlock(_b(5), ['first']);
      final second = jit.installShellBlock(_b(5), ['second']);
      expect(second.assumptions, ['second']);
      expect(jit.nativeBlock(_b(5))!.assumptions, ['second']);
    });

    test('install copies caller assumptions', () {
      final jit = _jit();
      final assumptions = ['a'];
      jit.installShellBlock(_b(5), assumptions);
      assumptions.add('late');
      expect(jit.nativeBlock(_b(5))!.assumptions, ['a']);
    });

    test('returned blocks are snapshots', () {
      final jit = _jit();
      final installed = jit.installShellBlock(_b(5), ['a']);
      installed.assumptions.add('mut');
      installed.machineCode.add(9);
      final fetched = jit.nativeBlock(_b(5))!;
      expect(fetched.assumptions, ['a']);
      expect(fetched.machineCode, isEmpty);
      fetched.assumptions.add('mut2');
      expect(jit.nativeBlock(_b(5))!.assumptions, ['a']);
    });

    test('deoptimize returns the removed block', () {
      final jit = _jit();
      jit.installShellBlock(_b(5), ['a']);
      final removed = jit.deoptimize(_b(5))!;
      expect(removed.bytecodeOffset, _b(5));
      expect(removed.target, TargetIsa.riscV);
      expect(removed.assumptions, ['a']);
      removed.assumptions.add('after');
      expect(jit.nativeBlock(_b(5)), isNull);
    });

    test('profile is null before first execution', () {
      expect(_jit().profile(_b(42)), isNull);
    });

    test('offsets are independent', () {
      final jit = _jit(threshold: 2);
      expect(jit.observeExecution(_b(1)), isFalse);
      expect(jit.observeExecution(_b(1)), isTrue);
      expect(jit.profile(_b(2)), isNull);
      expect(jit.observeExecution(_b(2)), isFalse);
      expect(jit.profile(_b(1))!.executionCount, _b(2));
      expect(jit.profile(_b(2))!.executionCount, _b(1));
    });

    test('config getter returns the config', () {
      final config = JitCompilerConfig(
        target: TargetIsa.x86,
        hotThreshold: _b(9),
      );
      expect(JitCompiler(config).config, config);
    });
  });

  group('equality', () {
    test('config equality and hash', () {
      final a = JitCompilerConfig(
        target: TargetIsa.x86,
        hotThreshold: _b(9),
      );
      final b = JitCompilerConfig(
        target: TargetIsa.x86,
        hotThreshold: _b(9),
      );
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a == JitCompilerConfig(target: TargetIsa.arm, hotThreshold: _b(9)),
        isFalse,
      );
      expect(
        a == JitCompilerConfig(target: TargetIsa.x86, hotThreshold: _b(8)),
        isFalse,
      );
      expect(a == 'config', isFalse);
    });

    test('profile equality and hash', () {
      final a = HotPathProfile(
        bytecodeOffset: _b(8),
        executionCount: _b(2),
        isHot: true,
      );
      final b = HotPathProfile(
        bytecodeOffset: _b(8),
        executionCount: _b(2),
        isHot: true,
      );
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a ==
            HotPathProfile(
              bytecodeOffset: _b(9),
              executionCount: _b(2),
              isHot: true,
            ),
        isFalse,
      );
      expect(
        a ==
            HotPathProfile(
              bytecodeOffset: _b(8),
              executionCount: _b(3),
              isHot: true,
            ),
        isFalse,
      );
      expect(
        a ==
            HotPathProfile(
              bytecodeOffset: _b(8),
              executionCount: _b(2),
              isHot: false,
            ),
        isFalse,
      );
      expect(a == 8, isFalse);
    });

    test('block equality and hash', () {
      NativeBlock mk() => NativeBlock(
            bytecodeOffset: _b(1),
            target: TargetIsa.arm,
            machineCode: [7],
            assumptions: ['a'],
          );
      expect(mk(), mk());
      expect(mk().hashCode, mk().hashCode);
      expect(
        mk() ==
            NativeBlock(
              bytecodeOffset: _b(2),
              target: TargetIsa.arm,
              machineCode: [7],
              assumptions: ['a'],
            ),
        isFalse,
      );
      expect(
        mk() ==
            NativeBlock(
              bytecodeOffset: _b(1),
              target: TargetIsa.x86,
              machineCode: [7],
              assumptions: ['a'],
            ),
        isFalse,
      );
      expect(
        mk() ==
            NativeBlock(
              bytecodeOffset: _b(1),
              target: TargetIsa.arm,
              machineCode: [8],
              assumptions: ['a'],
            ),
        isFalse,
      );
      expect(
        mk() ==
            NativeBlock(
              bytecodeOffset: _b(1),
              target: TargetIsa.arm,
              machineCode: [7, 7],
              assumptions: ['a'],
            ),
        isFalse,
      );
      expect(
        mk() ==
            NativeBlock(
              bytecodeOffset: _b(1),
              target: TargetIsa.arm,
              machineCode: [7],
              assumptions: ['b'],
            ),
        isFalse,
      );
      expect(
        mk() ==
            NativeBlock(
              bytecodeOffset: _b(1),
              target: TargetIsa.arm,
              machineCode: [7],
            ),
        isFalse,
      );
      expect(mk() == 'block', isFalse);
    });
  });

  group('sealed exhaustiveness', () {
    test('switch covers every isa', () {
      String render(TargetIsa t) => switch (t) {
            TargetIsa.riscV => 'riscv',
            TargetIsa.arm => 'arm',
            TargetIsa.x86 => 'x86',
          };
      expect(render(TargetIsa.riscV), 'riscv');
      expect(render(TargetIsa.arm), 'arm');
      expect(render(TargetIsa.x86), 'x86');
    });
  });
}
