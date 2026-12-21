/// Property tests for `coding_adventures_intel8008assembler`: closed
/// error vocabulary, determinism, and output shape over hostile text.
library;

import 'dart:io';

import 'package:coding_adventures_intel8008assembler/intel8008assembler.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart' as pbt;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// Hostile alphabet soup: ASCII punctuation, whitespace variants, and
/// astral/edge scalars.
pbt.Gen<String> hostileAsm(int minLen, int maxLen) {
  const pieces = [
    '\n',
    '\r',
    ' ',
    '\t',
    ';',
    ',',
    ':',
    '_',
    '\$',
    'HLT',
    'MVI',
    'B',
    '0',
    '9',
    'x',
    '+',
    '-',
    '.',
    '@',
    '"',
    "'",
    '\\',
    'é',
    'ß',
    'İ',
    '（',
    '￿',
    ' ',
  ];
  return pbt.Gen.list(
    minLen,
    maxLen,
    smallInt(0, pieces.length - 1),
  ).map((idx) => idx.map((i) => pieces[i]).join());
}

pbt.Gen<int> smallInt(int min, int max) =>
    pbt.Gen.integer(BigInt.from(min), BigInt.from(max)).map((v) => v.toInt());

/// Runs [assemble] and returns null on the expected error type.
List<int>? tryAssemble(String source) {
  try {
    return assemble(source);
  } on AssemblerError {
    return null;
  }
}

void checkVerdict(String name, pbt.Verdict verdict) {
  if (verdict is pbt.Fail) {
    throw StateError(
      'property $name failed: [${verdict.failureId}] ${verdict.message}',
    );
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('properties/only-assembler-error-escapes', (_) {
      checkVerdict(
        'closed-vocabulary',
        pbt.checkProperty<String>(
          BigInt.from(22501),
          pbt.PbtOptions(numTests: 400, seed: BigInt.from(22501)),
          (rng) => hostileAsm(0, 60).sample(rng),
          (input) {
            try {
              assemble(input);
            } on AssemblerError {
              return true;
            }
            return true;
          },
        ),
      );
      return const Pass();
    })
    ..add('properties/assemble-is-deterministic', (_) {
      checkVerdict(
        'determinism',
        pbt.checkProperty<String>(
          BigInt.from(22502),
          pbt.PbtOptions(numTests: 400, seed: BigInt.from(22502)),
          (rng) => hostileAsm(0, 60).sample(rng),
          (input) {
            final a = tryAssemble(input);
            final b = tryAssemble(input);
            if (a == null || b == null) {
              return a == null && b == null;
            }
            if (a.length != b.length) return false;
            for (var i = 0; i < a.length; i++) {
              if (a[i] != b[i]) return false;
            }
            return true;
          },
        ),
      );
      return const Pass();
    })
    ..add('properties/success-bytes-are-bytes', (_) {
      checkVerdict(
        'byte-range',
        pbt.checkProperty<String>(
          BigInt.from(22503),
          pbt.PbtOptions(numTests: 400, seed: BigInt.from(22503)),
          (rng) => hostileAsm(0, 60).sample(rng),
          (input) {
            final out = tryAssemble(input);
            if (out == null) return true;
            for (final byte in out) {
              if (byte < 0 || byte > 255) return false;
            }
            return true;
          },
        ),
      );
      return const Pass();
    })
    ..add('properties/blank-input-assembles-empty', (_) {
      checkVerdict(
        'blank-shape',
        pbt.checkProperty<String>(
          BigInt.from(22504),
          pbt.PbtOptions(numTests: 200, seed: BigInt.from(22504)),
          (rng) =>
              hostileAsm(0, 20).sample(rng).replaceAll(RegExp('[^ \t]'), ''),
          (input) {
            final out = tryAssemble(input);
            return out != null && out.isEmpty;
          },
        ),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
