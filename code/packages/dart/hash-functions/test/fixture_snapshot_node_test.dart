import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

import 'fixture_snapshot.dart';

void _expectThrowsFormatException(void Function() body) {
  try {
    body();
  } on FormatException {
    return;
  }
  throw BootstrapAssertionError('expected FormatException to be thrown');
}

void registerFixtureSnapshotNodeTests(Suite suite) {
  suite.add('snapshot-node/loads-and-parses-complete-snapshot', (ctx) {
    final document = loadFixtureDocument();
    expect(document['schema']).toBe('dt17-hash-functions-v1');
    expect(document['oracle']).toBe('dt17-exact-arithmetic-v1');

    final exhaustive = document['exhaustive'] as Map<String, dynamic>;
    final domain = exhaustive['domain'] as Map<String, dynamic>;
    expect(domain['lengths']).toEqual([0, 1, 2]);
    expect(domain['order']).toBe('length-then-lexicographic-bytes');
    expect(domain['count']).toBe(65793);
    expect(exhaustiveByteCount(exhaustive)).toBe(65793);

    final streams = exhaustive['expected_hex_streams'] as Map<String, dynamic>;
    const widths = <String, int>{
      'fnv1a_32': 8,
      'fnv1a_64': 16,
      'djb2': 16,
      'polynomial_rolling': 16,
      'polynomial_rolling_with_params': 16,
      'murmur3_32': 8,
      'murmur3_32_with_seed': 8,
      'siphash_2_4': 16,
    };
    final streamKeys = streams.keys.toSet();
    final widthKeys = widths.keys.toSet();
    expect(streamKeys.length).toBe(widthKeys.length);
    expect(streamKeys.containsAll(widthKeys)).toBeTruthy();

    for (final entry in widths.entries) {
      final stream = streams[entry.key] as String;
      final width = entry.value;
      validateExhaustiveHexStream(stream, count: 65793, width: width);
      var parsedValues = 0;
      for (final value in exhaustiveExpectedValues(
        stream,
        count: 65793,
        width: width,
      )) {
        expect(value >= BigInt.zero && value < (BigInt.one << (width * 4)))
            .toBeTruthy();
        parsedValues++;
      }
      expect(parsedValues).toBe(65793);
      for (final index in [0, 255, 256, 65792]) {
        final start = index * width;
        final value = stream.substring(start, start + width);
        final parsed = BigInt.parse(value, radix: 16);
        expect(parsed >= BigInt.zero && parsed < (BigInt.one << (width * 4)))
            .toBeTruthy();
      }
    }

    expect(exhaustiveInputAt(0)).toHaveLength(0);
    expect(exhaustiveInputAt(1)).toEqual([0]);
    expect(exhaustiveInputAt(255)).toEqual([254]);
    expect(exhaustiveInputAt(256)).toEqual([255]);
    expect(exhaustiveInputAt(257)).toEqual([0, 0]);
    expect(exhaustiveInputAt(65792)).toEqual([255, 255]);

    final sampleStream = streams['fnv1a_32'] as String;
    _expectThrowsFormatException(
      () => validateExhaustiveHexStream(
        sampleStream.substring(0, sampleStream.length - 1),
        count: 65793,
        width: 8,
      ),
    );
    _expectThrowsFormatException(
      () => validateExhaustiveHexStream(
        'g${sampleStream.substring(1)}',
        count: 65793,
        width: 8,
      ),
    );
    return const Pass();
  });
}

void main(List<String> args) {
  final suite = Suite();
  registerFixtureSnapshotNodeTests(suite);
  if (identical(1, 1.0)) {
    final out = StringBuffer();
    final err = StringBuffer();
    final summary = suite.run(out: out, errOut: err);
    if (err.isNotEmpty) {
      print(err.toString());
    }
    print(out.toString());
    if (summary.exitCode != 0) {
      throw StateError('TAP suite failed');
    }
    return;
  }
  runMain(suite, args).then((code) => exitCode = code);
}
