/// Fuzz campaign for `coding_adventures_interpreter_ir`, using
/// the in-lane `fuzz` package: hostile bytes decode into modules
/// (round-trip model) and mutate valid streams (only
/// [DeserialiseError] escapes). Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

const _alphabet = 'abcXYZ019_é世 \x00\x01\x7f\x80ÿ';

String _text(Uint8List input, int k, int maxLen) {
  final n = input[k % input.length] % (maxLen + 1);
  final out = StringBuffer();
  for (var i = 0; i < n; i++) {
    out.write(_alphabet[input[(k + 1 + i) % input.length] % _alphabet.length]);
  }
  return out.toString();
}

Operand _operand(Uint8List input, int k) {
  final b = input[k % input.length];
  switch (b % 6) {
    case 0:
      return OpVar(_text(input, k + 1, 6));
    case 1:
      return OpInt((b - 128) * 1000 + (input[(k + 1) % input.length] - 128));
    case 2:
      return OpFloat((b - 128) / 7);
    case 3:
      return OpBool(b & 1 == 0);
    case 4:
      return OpStr(_text(input, k + 1, 8));
    default:
      return OpBytes([
        for (var i = 0, n = b % 6; i < n; i++) input[(k + 1 + i) % input.length]
      ]);
  }
}

IIRInstr _instr(Uint8List input, int k) {
  final b = input[k % input.length];
  const ops = [
    'add',
    'const',
    'ret',
    'str_const',
    'trap',
    'jmp',
    'label',
    'call_builtin',
    'unknown_xyz',
    'catch',
    'landingpad',
    'global_load'
  ];
  return IIRInstr(
      op: ops[b % ops.length],
      dest: b & 1 == 0 ? null : _text(input, k + 1, 4),
      srcs: [for (var i = 0, n = b % 4; i < n; i++) _operand(input, k + 2 + i)],
      typeHint: ['u8', 'any', 'str', 'void', 'ref<exception>'][b % 5]);
}

IIRModule _module(Uint8List input) {
  final m = IIRModule(name: _text(input, 0, 10), language: _text(input, 1, 6));
  if (input[2 % input.length] & 1 == 0) {
    m.entryPoint = null;
  }
  if (input[3 % input.length] & 1 == 0) {
    m.strMaxBytes = input[4 % input.length] * 257;
  }
  int at(int k) => input[k % input.length];
  final nfns = at(5) % 3;
  for (var f = 0; f < nfns; f++) {
    final fn = IIRFunction(
        name: _text(input, 10 + f, 6),
        params: [
          for (var i = 0, n = at(11 + f) % 3; i < n; i++)
            (_text(input, 12 + f + i, 4), 'u8')
        ],
        returnType: 'u8',
        instructions: [
          for (var i = 0, n = at(13 + f) % 5; i < n; i++)
            _instr(input, 14 + f + i)
        ],
        registerCount: at(15) % 33);
    m.addOrReplace(fn);
  }
  return m;
}

bool _bytesEqual(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 8) {
      return const OutcomePass();
    }
    cov.recordEdge(input[0] % 32);

    // Model 1: built modules round-trip byte-identically and validate
    // deterministically.
    final m = _module(input);
    final bytes = serialise(m);
    final back = deserialise(bytes);
    if (!_bytesEqual(serialise(back), bytes)) {
      return const OutcomeCrash('model-divergence', ['round-trip']);
    }
    final v1 = m.validate();
    final v2 = m.validate();
    if (v1.length != v2.length) {
      return const OutcomeCrash('model-divergence', ['validate']);
    }
    cov.recordEdge(40 + bytes.length % 8);

    // Model 2: byte mutations either fail with DeserialiseError or
    // parse (and then re-serialise stably).
    final mutated = Uint8List.fromList(bytes);
    final nmut = 1 + input[6 % input.length] % 4;
    for (var i = 0; i < nmut; i++) {
      final at = input[(7 + i) % input.length] % mutated.length;
      mutated[at] = input[(11 + i) % input.length];
    }
    try {
      final parsed = deserialise(mutated);
      // Parsed: validate + re-serialise must hold without throwing.
      parsed.validate();
      final bytes2 = serialise(parsed);
      final back2 = deserialise(bytes2);
      if (!_bytesEqual(serialise(back2), bytes2)) {
        return const OutcomeCrash('model-divergence', ['reparse']);
      }
    } on DeserialiseError {
      cov.recordEdge(50);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 635); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 64,
          seed: seed ?? BigInt.from(635)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: round trips hold, only decode errors', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
