/// Hostile-input fuzz campaign for `coding_adventures_jvmclassfile`,
/// using the in-lane `fuzz` package: raw bytes (0–255 only, so the
/// RangeError input-byte boundaries — pinned by committed tests —
/// stay out of scope) drive [parseClassFile] directly plus mutated
/// valid classes. Only [ClassFileFormatError] may escape (every
/// on-wire integer is exactly representable here — no counter
/// analogue), and every input must produce the identical outcome
/// on a second run. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_jvmclassfile/jvmclassfile.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

String _hex(List<int> bytes) =>
    bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();

/// Canonical outcome string: the error text, or a stable structural
/// digest of the parsed class (same shape as the oracle dump).
String _outcome(List<int> input) {
  try {
    final f = parseClassFile(input);
    final parts = <String>[
      'V ${f.version.major} ${f.version.minor} ${f.accessFlags} '
          '${_hex(utf8.encode(f.thisClassName))} '
          '${_hex(utf8.encode(f.superClassName))}',
    ];
    for (var i = 0; i < f.constantPool.length; i++) {
      final e = f.constantPool[i];
      if (e == null) {
        parts.add('P $i null');
      } else if (e is CpUtf8) {
        parts.add('P $i U ${_hex(utf8.encode(e.value))}');
      } else if (e is CpInteger) {
        parts.add('P $i I ${e.value}');
      } else if (e is CpLong) {
        parts.add('P $i L ${e.value}');
      } else if (e is CpDouble) {
        final bits = ByteData(8)..setFloat64(0, e.value, Endian.big);
        parts.add('P $i D ${_hex(bits.buffer.asUint8List())}');
      } else if (e is CpClass) {
        parts.add('P $i C ${e.nameIndex}');
      } else if (e is CpString) {
        parts.add('P $i S ${e.stringIndex}');
      } else if (e is CpNameAndType) {
        parts.add('P $i N ${e.nameIndex} ${e.descriptorIndex}');
      } else if (e is CpFieldref) {
        parts.add('P $i F ${e.classIndex} ${e.nameAndTypeIndex}');
      } else if (e is CpMethodref) {
        parts.add('P $i M ${e.classIndex} ${e.nameAndTypeIndex}');
      }
    }
    for (final field in f.fields) {
      parts.add('F ${field.accessFlags} '
          '${_hex(utf8.encode(field.name))} '
          '${_hex(utf8.encode(field.descriptor))}');
    }
    for (final m in f.methods) {
      parts.add('M ${m.accessFlags} ${_hex(utf8.encode(m.name))} '
          '${_hex(utf8.encode(m.descriptor))}');
      for (final a in m.attributes) {
        if (a is MethodCode) {
          final c = a.code;
          parts.add('A C ${c.maxStack} ${c.maxLocals} ${_hex(c.code)} '
              '${c.nestedAttributes.map((n) => '${_hex(utf8.encode(n.name))}=${_hex(n.info)}').join(',')}');
        } else if (a is MethodRaw) {
          parts.add('A R ${_hex(utf8.encode(a.raw.name))} '
              '${_hex(a.raw.info)}');
        }
      }
    }
    return 'OK:${parts.join(';')}';
  } on ClassFileFormatError catch (e) {
    return 'ERR:$e';
  }
}

String runAll(Uint8List input) {
  final first = _outcome(input);
  if (_outcome(input) != first) {
    throw StateError('nondeterministic parse');
  }
  return first;
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  try {
    final first = runAll(input);
    cov.recordEdge(100 + (first.length % 16));
    if (runAll(input) != first) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    return const OutcomeCrash('model-divergence', ['unexpected-throw']);
  }
}

List<int> _richBytes() =>
    buildMinimalClassFile(const BuildMinimalClassFileParams(
        className: 'demo/Rich',
        methodName: 'run',
        descriptor: '(I)Ljava/lang/String;',
        code: [0x2A, 0xB1],
        maxStack: 4,
        maxLocals: 3,
        constants: [
          IntegerConstant(-42),
          IntegerConstant(2147483647),
          StringConstant('héllo→world✓'),
        ]));

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('fuzz/parse-never-escapes', (_) {
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList([0xCA, 0xFE, 0xBA, 0xBE]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(64, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
        Uint8List.fromList(_richBytes()),
        Uint8List.fromList(buildMinimalClassFile(
            const BuildMinimalClassFileParams(
                className: 'C', methodName: 'm', descriptor: '()V'))),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 3000, seed: BigInt.from(22221)),
        target,
      );
      if (report.crashes.isNotEmpty) {
        throw StateError(
          'fuzz crashes: ${report.crashes.take(5).join('; ')}',
        );
      }
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
