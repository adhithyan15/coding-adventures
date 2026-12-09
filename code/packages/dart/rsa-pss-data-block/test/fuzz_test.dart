/// Fuzz campaign for `coding_adventures_rsa_pss_data_block`,
/// using the in-lane `fuzz` package: hostile bytes frame data
/// blocks and policies, and the model asserts validation only
/// ever throws the lane errors, stays deterministic, and keeps
/// accepted blocks canonical. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_rsa_pss_data_block/rsa_pss_data_block.dart';
import 'package:test/test.dart';

Object _run(Uint8List input) {
  if (input.length < 2) {
    return const RsaPssDataBlockError(DataBlockTooShortForSalt());
  }
  final saltLength = input[0] % 17;
  final limit = 1 + (input[1] % 48);
  final block = Uint8List.sublistView(input, 2);
  try {
    final policy = RsaPssDataBlockPolicy(saltLength, limit);
    return validateRsaPssDataBlock(block, policy);
  } on RsaPssDataBlockError catch (e) {
    return e;
  } on RsaPssDataBlockPolicyError catch (e) {
    return e;
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  cov.recordEdge(40 + input.length % 32);

  try {
    final a = _run(input);
    cov.recordEdge(a is ValidatedRsaPssDataBlock ? 80 : 81);
    final b = _run(input);
    if (a is ValidatedRsaPssDataBlock && b is ValidatedRsaPssDataBlock) {
      if (a.paddingStringLength != b.paddingStringLength ||
          a.salt.length != b.salt.length) {
        return OutcomeCrash('flaky-validate', ['determinism']);
      }
    } else if (a != b) {
      return OutcomeCrash('flaky-validate', ['determinism']);
    }
    if (a is ValidatedRsaPssDataBlock) {
      // Accepted blocks are canonical: zero padding, a 0x01
      // delimiter, and coherent views.
      if (a.paddingStringLength + 1 + a.salt.length != a.dataBlock.length) {
        return OutcomeCrash('bad-shape', ['decode']);
      }
      if (a.dataBlock[a.paddingStringLength] != rsaPssDataBlockDelimiter) {
        return OutcomeCrash('bad-delimiter', ['decode']);
      }
      for (var index = 0; index < a.paddingStringLength; index++) {
        if (a.dataBlock[index] != 0) {
          return OutcomeCrash('bad-padding', ['decode']);
        }
      }
    } else if (a is RsaPssDataBlockError || a is RsaPssDataBlockPolicyError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on RsaPssDataBlockError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } on RsaPssDataBlockPolicyError {
    // Unreachable: _run catches every policy error too.
    return OutcomeCrash('policy-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x02, 0x08, 0, 0, 0, 0, 0, 1, 0xaa, 0xbb]),
      Uint8List.fromList([0x00, 0x06, 0, 0, 0, 0, 0, 1]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0x01)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 707); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(707)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, well-formed', () {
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
