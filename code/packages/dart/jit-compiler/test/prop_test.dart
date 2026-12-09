/// Property tests for `coding_adventures_jit_compiler` over
/// the in-lane `pbt` package: a count/registry model predicts
/// every observation, validation bands are exact, and Debugs
/// stay hygienic over hostile assumptions. Fixed seeds.
library;

import 'package:coding_adventures_jit_compiler/jit_compiler.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);
BigInt get _max64 => (BigInt.one << 64) - BigInt.one;

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

const _pool = [
  0x61,
  0x22,
  0x5c,
  0x0a,
  0x0d,
  0x09,
  0x00,
  0x01,
  0x07,
  0x1f,
  0x7f,
  0x80,
  0x9f,
  0xa0,
  0xad,
  0x200b,
  0x2028,
  0x2603,
  0x10348,
  0xfeff,
  0xfffe,
  0x20,
  0xe0001,
  0xfdd0,
];

String _str(List<int> state, int maxLen) {
  final len = (_next(state) >> 16) % (maxLen + 1);
  return String.fromCharCodes([
    for (var i = 0; i < len; i++) _pool[(_next(state) >> 16) % _pool.length],
  ]);
}

bool _hygienic(String s) {
  for (final r in s.runes) {
    if (r < 0x20 || (r >= 0x7f && r <= 0x9f)) {
      return false;
    }
  }
  return true;
}

void main() {
  group('properties', () {
    test('model predicts every observation', () {
      _check(
        'jit model',
        checkProperty<BigInt>(
          _b(19001),
          PbtOptions(numTests: 200, seed: _b(19001)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) => (_next(state) >> 16) % n;
            final threshold = _b(1 + draw(5));
            final jit = JitCompiler(
              JitCompilerConfig(
                target: TargetIsa.values[draw(3)],
                hotThreshold: threshold,
              ),
            );
            // Model: counts and installed assumption lists.
            final counts = <BigInt, BigInt>{};
            final blocks = <BigInt, List<String>>{};
            final ops = 4 + draw(24);
            for (var i = 0; i < ops; i++) {
              final off = _b(draw(6));
              switch (draw(6)) {
                case 0:
                  final want =
                      (counts[off] ?? BigInt.zero) + BigInt.one == threshold;
                  if (jit.observeExecution(off) != want) {
                    return false;
                  }
                  counts[off] = (counts[off] ?? BigInt.zero) + BigInt.one;
                case 1:
                  final got = jit.profile(off);
                  final wantCount = counts[off];
                  if (wantCount == null ? got != null : got == null) {
                    return false;
                  }
                  if (wantCount != null &&
                      (got!.executionCount != wantCount ||
                          got.isHot != (wantCount >= threshold) ||
                          got.bytecodeOffset != off)) {
                    return false;
                  }
                case 2:
                  final assumptions = [
                    for (var k = 0, n = draw(3); k < n; k++) _str(state, 4),
                  ];
                  final got = jit.installShellBlock(off, assumptions);
                  blocks[off] = assumptions;
                  if (got.bytecodeOffset != off ||
                      got.machineCode.isNotEmpty ||
                      got.assumptions.length != assumptions.length) {
                    return false;
                  }
                case 3:
                  if (jit.hasNativeBlock(off) != blocks.containsKey(off)) {
                    return false;
                  }
                case 4:
                  final got = jit.nativeBlock(off);
                  final want = blocks[off];
                  if (want == null ? got != null : got == null) {
                    return false;
                  }
                  if (want != null &&
                      (got!.bytecodeOffset != off ||
                          got.assumptions.length != want.length)) {
                    return false;
                  }
                case 5:
                  final got = jit.deoptimize(off);
                  final had = blocks.remove(off) != null;
                  if ((got != null) != had) {
                    return false;
                  }
                  if (got != null && got.bytecodeOffset != off) {
                    return false;
                  }
              }
            }
            return _hygienic(jit.toString());
          },
        ),
      );
    });

    test('threshold validation is exactly 1..2^64 - 1', () {
      _check(
        'threshold band',
        checkProperty<BigInt>(
          _b(19002),
          PbtOptions(numTests: 200, seed: _b(19002)),
          (rng) => Gen.integer(_b(-5), _max64 + _b(5)).sample(rng),
          (t) {
            var threw = false;
            try {
              JitCompilerConfig(target: TargetIsa.arm, hotThreshold: t);
            } on ArgumentError {
              threw = true;
            }
            return threw == (t <= BigInt.zero || t > _max64);
          },
        ),
      );
    });

    test('offset validation is exactly 0..2^64 - 1', () {
      _check(
        'offset band',
        checkProperty<BigInt>(
          _b(19003),
          PbtOptions(numTests: 200, seed: _b(19003)),
          (rng) => Gen.integer(_b(-5), _max64 + _b(5)).sample(rng),
          (off) {
            final jit = JitCompiler(
              JitCompilerConfig(
                target: TargetIsa.arm,
                hotThreshold: BigInt.one,
              ),
            );
            final want = off < BigInt.zero || off > _max64;
            bool throws(Object? Function() f) {
              try {
                f();
              } on ArgumentError {
                return true;
              }
              return false;
            }

            return throws(() => jit.observeExecution(off)) == want &&
                throws(() => jit.profile(off)) == want &&
                throws(() => jit.installShellBlock(off, [])) == want &&
                throws(() => jit.hasNativeBlock(off)) == want &&
                throws(() => jit.nativeBlock(off)) == want &&
                throws(() => jit.deoptimize(off)) == want;
          },
        ),
      );
    });
  });
}
