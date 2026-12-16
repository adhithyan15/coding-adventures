/// Hostile-input fuzz campaign for `coding_adventures_ldpformat`,
/// using the in-lane `fuzz` package: raw bytes (0–255 only, so the
/// RangeError input-byte boundaries — pinned by committed tests —
/// stay out of scope) drive [readLdp] directly plus mutated valid
/// files. Only [LdpReadError] — or [RangeError] for on-wire `u64`
/// values above the counter range — may escape, and every input
/// must produce the identical outcome on a second run. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_ldpformat/ldpformat.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

String _hex(List<int> bytes) =>
    bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();

/// Canonical outcome string: the error text, or a stable structural
/// digest of the parsed file (same shape as the oracle dump).
String _outcome(List<int> input) {
  try {
    final file = readLdp(input);
    final parts = <String>[
      'H ${file.header.version.$1} ${file.header.version.$2} '
          '${_hex(utf8.encode(file.header.language))} ${file.header.flags}',
    ];
    for (final m in file.modules) {
      parts.add('M ${_hex(utf8.encode(m.name))}');
      for (final f in m.functions) {
        parts.add('F ${_hex(utf8.encode(f.name))} '
            '${f.params.map(_hexParam).join(",")} '
            '${f.callCount} ${f.totalSelfTimeNs} '
            '${f.typeStatus.asU8} ${f.promotionState.asU8}');
        for (final i in f.instructions) {
          parts.add('I ${i.instrIndex} ${_hex(utf8.encode(i.opcode))} '
              '${i.observationCount} ${i.observedKind.asU8} '
              '${i.observationCountAtPromotion} '
              '${i.timeToFirstObservationNs} ${i.timeToPromotionNs} '
              '${i.typesSeen.map((t) => '${_hex(utf8.encode(t.$1))}:${t.$2}').join(",")}');
        }
      }
    }
    return 'OK:${parts.join(";")}';
  } on LdpReadError catch (e) {
    return 'ERR:$e';
  } on RangeError {
    return 'ERR:counter-range';
  }
}

String _hexParam(String s) => _hex(utf8.encode(s));

String runAll(Uint8List input) {
  final first = _outcome(input);
  if (_outcome(input) != first) {
    throw StateError('nondeterministic read');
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

List<int> _validBytes() => writeLdp(LdpFile(
      header: Header(version: (1, 0), language: 'twig', flags: 3),
      modules: [
        ModuleRecord(name: 'm', functions: [
          FunctionRecord(
            name: 'f',
            params: ['int'],
            callCount: 9,
            totalSelfTimeNs: 8,
            typeStatus: TypeStatus.partiallyTyped,
            promotionState: PromotionState.jiTted,
            instructions: [
              InstructionRecord(
                instrIndex: 0,
                opcode: 'const',
                observationCount: 7,
                observedKind: ObservedKind.poly,
                observationCountAtPromotion: 6,
                timeToFirstObservationNs: 5,
                timeToPromotionNs: 4,
                typesSeen: [('bool', 3)],
              ),
            ],
          ),
        ]),
      ],
    ));

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('fuzz/read-never-escapes', (_) {
      final seeds = [
        Uint8List(0),
        Uint8List.fromList([0]),
        Uint8List.fromList(List.filled(64, 0xFF)),
        Uint8List.fromList(List.filled(64, 0)),
        Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
        Uint8List.fromList(_validBytes()),
        Uint8List.fromList(writeLdp(LdpFile(
          header: Header(version: (1, 0), language: 'twig', flags: 0),
          modules: [],
        ))),
      ];
      final report = fuzzTarget(
        seeds,
        FuzzOptions(maxIterations: 3000, seed: BigInt.from(22121)),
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
