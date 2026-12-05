/// Full 85-case `test-bootstrap-v1` corpus replay, canonical round-trip check,
/// sabotage parity check, and corpus-malformed error paths.
library;

import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:test/test.dart' hide expect;

File _locateCorpus() {
  const rel = '../../../specs/fixtures/test-bootstrap-v1/cases.tfv';
  final direct = File(rel);
  if (direct.existsSync()) return direct;
  return File('code/specs/fixtures/test-bootstrap-v1/cases.tfv');
}

void main() {
  group('test-bootstrap-v1 85-case corpus replay', () {
    final corpusText = _locateCorpus().readAsStringSync();
    final records = parseTfvFile(corpusText);

    test('loads all 85 records and re-encodes each record line byte-for-byte',
        () {
      expect(records.length).toBe(85);
      final rawRecordLines = corpusText
          .split('\n')
          .skip(1)
          .where((line) => line.isNotEmpty && !line.startsWith('#'))
          .toList();
      expect(rawRecordLines.length).toBe(85);
      for (var i = 0; i < records.length; i++) {
        expect(encodeTfvRecord(records[i])).toBe(rawRecordLines[i]);
      }
    });

    test('passes all 85 self-corpus cases under normal mode', () {
      final suite = buildSelfCorpusSuite(records);
      final out = StringBuffer();
      final summary = suite.run(out: out);
      expect(summary.bailed).toBeFalsy();
      expect(summary.total).toBe(85);
      expect(summary.passed).toBe(85);
      expect(summary.failed).toBe(0);
      expect(summary.exitCode).toBe(0);
    });

    test(
        'sabotage mode fails exactly the failing deep_equal/error_is cases with corpus-mismatch',
        () {
      final expectedSabotaged = <String>{};
      for (final record in records) {
        final op = (record.fields['op'] as TfvText).value;
        if (op == 'deep_equal' || op == 'error_is') {
          final verdict = (record.fields['verdict'] as TfvText).value;
          if (verdict == 'fail') {
            expectedSabotaged.add(record.id);
          }
        }
      }

      final suite = buildSelfCorpusSuite(records);
      final out = StringBuffer();
      final summary = suite.run(options: Options(sabotage: true), out: out);
      expect(summary.bailed).toBeFalsy();
      expect(summary.exitCode).toBe(1);

      final actualSabotaged = <String>{};
      for (final outcome in summary.outcomes) {
        if (outcome.verdict case Fail(:final failureId)) {
          expect(failureId).toBe(fidCorpusMismatch);
          actualSabotaged.add(outcome.id);
        }
      }
      expect(actualSabotaged.length).toBe(expectedSabotaged.length);
      expect(actualSabotaged.containsAll(expectedSabotaged)).toBeTruthy();
    });

    test(
        'reports corpus-malformed / corpus-mismatch on synthetic broken records',
        () {
      final broken = <TfvRecord>[
        const TfvRecord('missing-op', {}),
        const TfvRecord('non-text-op', {'op': TfvNull()}),
        const TfvRecord('unknown-op', {'op': TfvText('nope')}),
        const TfvRecord('bad-verdict', {
          'op': TfvText('deep_equal'),
          'actual': TfvNull(),
          'expected': TfvNull(),
          'verdict': TfvText('maybe'),
        }),
        const TfvRecord('bad-raised', {
          'op': TfvText('error_is'),
          'raised': TfvBool(true),
          'expected': TfvText('E'),
          'verdict': TfvText('pass'),
        }),
        const TfvRecord('bad-valid-type', {
          'op': TfvText('failure_id_valid'),
          'input': TfvText('panic'),
          'valid': TfvNull(),
        }),
        const TfvRecord('bad-outputs-type', {
          'op': TfvText('splitmix64'),
          'seed': TfvNull(),
          'outputs': TfvList([]),
        }),
        TfvRecord('bad-outputs-list', {
          'op': const TfvText('splitmix64'),
          'seed': TfvInt(BigInt.zero),
          'outputs': const TfvNull(),
        }),
        TfvRecord('bad-outputs-elem', {
          'op': const TfvText('splitmix64'),
          'seed': TfvInt(BigInt.zero),
          'outputs': const TfvList([TfvNull()]),
        }),
        TfvRecord('bad-fnv-input', {
          'op': const TfvText('fnv1a64'),
          'input': const TfvText('a'),
          'hash': TfvInt(BigInt.zero),
        }),
        TfvRecord('bad-shuffle-ids', {
          'op': const TfvText('shuffle'),
          'seed': TfvInt(BigInt.zero),
          'ids': const TfvList([TfvNull()]),
          'order': const TfvList([]),
        }),
      ];

      final suite = buildSelfCorpusSuite(broken);
      final out = StringBuffer();
      final summary = suite.run(out: out);
      expect(summary.exitCode).toBe(1);
      expect(summary.failed).toBe(broken.length);
      for (final outcome in summary.outcomes) {
        final f = outcome.verdict as Fail;
        expect(f.failureId).toBe(fidCorpusMalformed);
      }

      // Also exercise mismatch paths on splitmix64, fnv1a64, shuffle, sub_seed, tfv_reject
      final mismatches = <TfvRecord>[
        TfvRecord('sm-mismatch', {
          'op': const TfvText('splitmix64'),
          'seed': TfvInt(BigInt.zero),
          'outputs': TfvList([TfvInt(BigInt.zero)]),
        }),
        TfvRecord('fnv-mismatch', {
          'op': const TfvText('fnv1a64'),
          'input': TfvBytes(
            _locateCorpus().readAsBytesSync().sublist(0, 1),
          ),
          'hash': TfvInt(BigInt.zero),
        }),
        TfvRecord('shuf-mismatch', {
          'op': const TfvText('shuffle'),
          'seed': TfvInt(BigInt.zero),
          'ids': const TfvList([TfvText('a'), TfvText('b')]),
          'order': const TfvList([TfvText('b'), TfvText('a')]),
        }),
        TfvRecord('sub-mismatch', {
          'op': const TfvText('sub_seed'),
          'seed': TfvInt(BigInt.zero),
          'test_id': const TfvText('a'),
          'sub_seed': TfvInt(BigInt.zero),
        }),
        const TfvRecord('tfv-accept-unexpected', {
          'op': TfvText('tfv_reject'),
          'text': TfvText('tfv 1\n'),
        }),
      ];
      final mismatchSuite = buildSelfCorpusSuite(mismatches);
      final mismatchOut = StringBuffer();
      final mismatchSummary = mismatchSuite.run(out: mismatchOut);
      expect(mismatchSummary.failed).toBe(mismatches.length);
      for (final outcome in mismatchSummary.outcomes) {
        final f = outcome.verdict as Fail;
        expect(f.failureId).toBe(fidCorpusMismatch);
      }
    });
  });
}
