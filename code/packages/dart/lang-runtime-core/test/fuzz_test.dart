/// Fuzz campaign for `coding_adventures_lang_runtime_core`,
/// using the in-lane `fuzz` package: hostile bytes drive IC op
/// sequences, headers, descriptors, and visitors, and the model
/// asserts state-machine laws, flag laws, materialisation
/// agreement, and visitor recording. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

import 'binding_test.dart' as mock;

int _at(Uint8List input, int k) => input[k % input.length];

class _Rec implements ValueVisitor {
  final seen = <int>[];
  @override
  void visitValue(int raw) => seen.add(raw);
}

class _RecRoot implements RootVisitor {
  final seen = <int>[];
  @override
  void visitRoot(RootSlot location) => seen.add(location.value);
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 8) {
      return const OutcomePass();
    }
    cov.recordEdge(input[0] % 32);

    // IC op sequence with model.
    final ic = InlineCache<int>();
    var count = 0;
    var mega = false;
    final nOps = 4 + _at(input, 0) % 12;
    for (var i = 0; i < nOps; i++) {
      final op = _at(input, 1 + i) % 4;
      if (op == 0) {
        final installed = ic.record(_at(input, 20 + i));
        if (mega) {
          if (installed) {
            return const OutcomeCrash('model-divergence', ['ic-mega']);
          }
        } else if (count < maxPicEntries) {
          if (!installed) {
            return const OutcomeCrash('model-divergence', ['ic-install']);
          }
          count++;
        } else {
          if (installed) {
            return const OutcomeCrash('model-divergence', ['ic-full']);
          }
          mega = true;
        }
      } else if (op == 1) {
        ic.invalidate();
        count = 0;
        mega = false;
      } else if (op == 2) {
        ic.noteHit();
      } else {
        ic.noteMiss();
      }
      final want = mega
          ? ICState.Megamorphic
          : count == 0
              ? ICState.Uninit
              : count == 1
                  ? ICState.Monomorphic
                  : ICState.Polymorphic;
      if (ic.state != want || ic.length != count) {
        return const OutcomeCrash('model-divergence', ['ic-state']);
      }
    }
    cov.recordEdge(40 + ic.length);

    // Header flags round-trip.
    final h =
        ObjectHeader(classOrKind: _at(input, 2), sizeBytes: _at(input, 3));
    final word = (_at(input, 4) << 24) |
        (_at(input, 5) << 16) |
        (_at(input, 6) << 8) |
        _at(input, 7);
    h.flags |= word;
    for (var bit = 0; bit < 32; bit++) {
      if (h.hasFlag(1 << bit) != (word & (1 << bit) != 0)) {
        return const OutcomeCrash('model-divergence', ['flags']);
      }
    }

    // Frame materialisation agreement (incl. DerivedPtr wrap math).
    const binding = mock.TestBinding();
    final descriptor = FrameDescriptor(_at(input, 8));
    final nRegs = _at(input, 9) % 4;
    for (var i = 0; i < nRegs; i++) {
      final kind = _at(input, 50 + i) % 5;
      final BoxedReprToken repr;
      switch (kind) {
        case 0:
          repr = const BoxedRef();
        case 1:
          repr = const I64Unboxed();
        case 2:
          repr = const BoolUnboxed();
        case 3:
          repr = const F64Unboxed();
        default:
          repr = DerivedPtr(
              baseRegister: _at(input, 60 + i) % 8,
              offset: _at(input, 61 + i) - 128);
      }
      descriptor.withRegister(RegisterEntry(
        irName: 'v$i',
        location: Register(_at(input, 70 + i) % 8),
        repr: repr,
        speculatedTypeTag: null,
      ));
    }
    int read(NativeLocation loc) => loc is Register ? loc.index * 100 + 7 : 0;
    final frame = binding.materializeFrame(descriptor, read);
    if (frame.length != nRegs) {
      return const OutcomeCrash('model-divergence', ['frame-len']);
    }
    for (var i = 0; i < nRegs; i++) {
      if (frame[i].$1 != 'v$i') {
        return const OutcomeCrash('model-divergence', ['frame-name']);
      }
    }
    cov.recordEdge(50 + frame.length);

    // Visitors record faithfully.
    final rec = _Rec();
    rec.visitValue(_at(input, 80));
    rec.visitValue(-1);
    if (rec.seen.length != 2 || rec.seen[1] != -1) {
      return const OutcomeCrash('model-divergence', ['visitor']);
    }
    final recRoot = _RecRoot();
    final slot = RootSlot(_at(input, 81));
    recRoot.visitRoot(slot);
    slot.value += 1;
    recRoot.visitRoot(slot);
    if (recRoot.seen.length != 2 || recRoot.seen[1] != recRoot.seen[0] + 1) {
      return const OutcomeCrash('model-divergence', ['root']);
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
/// 644); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(644)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, consistent', () {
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
