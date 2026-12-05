/// Hostile-input fuzz campaign for the rans lane over the in-lane
/// `fuzz` package: hostile tables (zero/huge/oversized counts),
/// hostile symbol streams (out-of-range symbols), and hostile decoder
/// bytes (short headers, huge states, truncation). Table building
/// must throw only [FormatException], puts only [RangeError], and
/// decoding must never throw; valid round-trips must be exact and
/// deterministic. Fixed seed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rans/rans.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  cov.recordEdge(input.length % 64);
  var cursor = 0;
  int next() => cursor < input.length ? input[cursor++] : 0;

  try {
    // Hostile table: 0..300 symbols, hostile magnitudes.
    final n = next() % 2 == 0 ? next() % 6 : next();
    final counts = <int>[];
    for (var i = 0; i < n && i < 300; i++) {
      final b = next();
      counts.add(switch (b % 6) {
        0 => 0,
        1 => 1,
        2 => b,
        3 => b * 1000,
        4 => 0xFFFFFFFF,
        _ => 1 << 17,
      });
    }
    cov.recordEdge(counts.length % 32);

    AnsTable? table;
    try {
      table = AnsTable(counts);
    } on FormatException {
      return const OutcomePass();
    } on RangeError {
      return const OutcomePass();
    }
    cov.recordEdge(table.m % 64);

    // Hostile symbols: in- and out-of-range.
    final len = next() % 40;
    final symbols = <int>[];
    for (var i = 0; i < len; i++) {
      final b = next();
      symbols.add(switch (b % 4) {
        0 => table.alphabetSize == 0 ? 0 : b % table.alphabetSize,
        1 => b,
        2 => 255,
        _ => 300,
      });
    }

    Uint8List? bytes;
    try {
      final enc = RansEncoder(table);
      for (final s in symbols.reversed) {
        enc.put(s);
      }
      bytes = enc.finish();
    } on RangeError {
      return const OutcomePass();
    }
    cov.recordEdge(bytes.length % 64);

    // Truncate the stream hostilely (possibly below the header).
    final cut = next() % (bytes.length + 3);
    final hostile = bytes.sublist(0, bytes.length - cut.clamp(0, bytes.length));
    RansDecoder? dec;
    try {
      dec = RansDecoder(table, hostile);
    } on FormatException {
      return const OutcomePass();
    }
    // Decode exactly the encoded count; garbage is fine, throws are not.
    final got = <int>[];
    for (var i = 0; i < symbols.length; i++) {
      got.add(dec.get());
    }
    for (var i = 0; i < symbols.length; i++) {
      if (cut == 0 && got[i] != symbols[i]) {
        return const OutcomeCrash('model-divergence', ['round-trip']);
      }
    }

    // Determinism: rebuild and compare bytes.
    final enc2 = RansEncoder(table);
    for (final s in symbols.reversed) {
      enc2.put(s);
    }
    final bytes2 = enc2.finish();
    if (bytes2.length != bytes.length) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    for (var i = 0; i < bytes.length; i++) {
      if (bytes2[i] != bytes[i]) {
        return const OutcomeCrash('model-divergence', ['nondeterministic']);
      }
    }
    return const OutcomePass();
  } catch (_) {
    // Table/put/decode errors are caught above; anything else is a
    // fail-closed violation.
    return const OutcomeCrash('unexpected-throw', ['rans']);
  }
}

void main() {
  test('fuzz hostile tables streams and bytes', () {
    final corpus = <Uint8List>[
      Uint8List.fromList([2, 3, 1, 0, 0, 1, 0]),
      Uint8List.fromList([0]),
      Uint8List.fromList(List<int>.filled(20, 255)),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 3000, seed: BigInt.from(1717), maxInputLen: 64),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(3000));
  });
}
