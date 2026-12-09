/// Behavioral mirrors of `tests/property_fuzz.rs` tests 4–5:
/// the VER05 property-engine campaign and the VER06 bounded
/// fuzz campaign, driven by the in-lane `pbt`/`fuzz` ports
/// with the same seeds and options as the reference tests.
/// (Test 6 mutates the `bounded_json` parser boundary — a
/// different crate — and is documented as not ported.)
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart' as fz;
import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

import 'support.dart' as s;

final BigInt _seed = BigInt.parse('47424c3035504254', radix: 16);
final BigInt _fuzzSeed = BigInt.parse('47424c303546555a', radix: 16);

void main() {
  group('mirrors engines', () {
    test(
        'ver05 property engine checks reference with replayable seed and shrinking',
        () {
      final options = PbtOptions(
        numTests: 4096,
        maxRetries: 100,
        maxShrinkSteps: 128,
        isCI: false,
      );
      var mixedAccepts = 0;
      var mixedRefusals = 0;
      bool property(s.EngineCase kase) {
        if (s.tryReduce(kase.previous, kase.tick, kase.changes)
            is ActionFrame) {
          mixedAccepts += 1;
        } else {
          mixedRefusals += 1;
        }
        return s.tryReduce(kase.previous, kase.tick, kase.changes) ==
            s.referenceReduce(kase.previous, kase.tick, kase.changes);
      }

      (s.EngineCase, int) shrink(
        s.EngineCase kase,
        bool Function(s.EngineCase) prop,
        int maxSteps,
      ) {
        var smallest = kase;
        var steps = 0;
        while (smallest.changes.isNotEmpty) {
          final candidate = smallest.truncate(smallest.changes.length ~/ 2);
          if (!prop(candidate)) {
            smallest = candidate;
            steps += 1;
          } else {
            break;
          }
        }
        return (smallest, steps);
      }

      expect(
        checkProperty<s.EngineCase>(
          _seed,
          options,
          (rng) => s.engineCase(rng),
          property,
          shrink,
        ),
        isA<Pass>(),
      );

      var validAccepts = 0;
      var longAccepts = 0;
      bool validProperty(s.EngineCase kase) {
        final actual = s.tryReduce(kase.previous, kase.tick, kase.changes);
        if (actual is ActionFrame) {
          validAccepts += 1;
          if (kase.changes.length >= 64) {
            longAccepts += 1;
          }
          return actual.axes.every((value) => value != -32768) &&
              actual.playerId == kase.previous.playerId &&
              actual.tick == kase.tick;
        } else {
          return false;
        }
      }

      expect(
        checkProperty<s.EngineCase>(
          _seed ^ BigInt.from(0xa5a55a5a),
          options,
          (rng) => s.validEngineCase(rng),
          validProperty,
          shrink,
        ),
        isA<Pass>(),
      );
      expect(validAccepts, options.numTests);
      expect(longAccepts > 1000, isTrue);
      expect(mixedAccepts > 0 && mixedRefusals > 0, isTrue);

      // Prove the framework invokes the registered shrinker when a property
      // fails, without treating a fabricated failure as implementation evidence.
      final shrinkProbe = s.EngineCase(
        previous: InputState(
          playerId: PlayerId(1),
          heldButtons: s.b(0),
          axes: List.filled(axisSlotCount, 0),
        ),
        tick: s.b(0),
        changes: [s.button(0, true), s.button(0, false)],
      );
      final probeFailure = checkProperty<s.EngineCase>(
        _seed,
        PbtOptions(
          numTests: 1,
          maxRetries: options.maxRetries,
          maxShrinkSteps: options.maxShrinkSteps,
          isCI: false,
        ),
        (_) => shrinkProbe,
        (_) => false,
        shrink,
      );
      expect(probeFailure, isA<Fail>());
      final message = (probeFailure as Fail).message;
      expect(message.contains('after 2 shrink steps'), isTrue);
      expect(message.contains('changes: []'), isTrue);
    });

    test('ver06 bounded campaign mutates valid biased typed inputs', () {
      final rng = SplitMix64(_fuzzSeed);
      final corpus = <Uint8List>[
        Uint8List.fromList(
          s.encodeEngineCase(
            s.EngineCase(
              previous: InputState(
                playerId: PlayerId(0xffffffff),
                heldButtons: s.b(0),
                axes: List.filled(axisSlotCount, 0),
              ),
              tick: s.u64max,
              changes: [s.button(63, true), s.button(63, false)],
            ),
          ),
        ),
        Uint8List.fromList([0, 0, 0, 0]), // short-header refusal
      ];
      // Valid-biased seeds include long traces; malformed seeds exercise frame
      // framing and oversized-count refusal before mutation begins.
      for (final count in [1, 8, 64, 255, 256]) {
        final kase = s.engineCase(rng);
        final changes = List.of(kase.changes);
        if (changes.length > count) {
          changes.length = count;
        }
        while (changes.length < count) {
          changes.add(s.button(changes.length % 64, true));
        }
        corpus.add(
          Uint8List.fromList(
            s.encodeEngineCase(
              s.EngineCase(
                previous: kase.previous,
                tick: kase.tick,
                changes: changes,
              ),
            ),
          ),
        );
      }
      final over = s.engineCase(rng);
      final overChanges = List.of(over.changes);
      if (overChanges.length > 257) {
        overChanges.length = 257;
      }
      while (overChanges.length < 257) {
        overChanges.add(s.button(0, true));
      }
      corpus.add(
        Uint8List.fromList(
          s.encodeEngineCase(
            s.EngineCase(
              previous: over.previous,
              tick: over.tick,
              changes: overChanges,
            ),
          ),
        ),
      );

      var accepted = 0;
      var refused = 0;
      var invocations = 0;
      final buckets = List.filled(5, 0);
      final options = fz.FuzzOptions(
        maxIterations: 4096,
        seed: _fuzzSeed,
        maxInputLen: 2048,
        baseEnergy: 4,
      );
      final report = fz.fuzzTarget(corpus, options, (input, coverage) {
        invocations += 1;
        final decoded = s.decodeEngineCase(input);
        final int bucket;
        if (decoded == null) {
          bucket = input.length < 54 ? 0 : 1;
        } else if (decoded.changes.length > maxChanges) {
          bucket = 2;
        } else {
          final actual = s.tryReduce(
            decoded.previous,
            decoded.tick,
            decoded.changes,
          );
          final expected = s.referenceReduce(
            decoded.previous,
            decoded.tick,
            decoded.changes,
          );
          if (actual != expected) {
            return const fz.OutcomeCrash('model-mismatch', ['model']);
          }
          if (actual is ActionFrame) {
            accepted += 1;
            bucket = decoded.changes.length >= 64 ? 3 : 2;
          } else {
            refused += 1;
            bucket = 4;
          }
        }
        buckets[bucket] += 1;
        // Semantic categories guide the corpus. These IDs describe the
        // explicit target buckets above and are not native branch counters.
        coverage.recordEdge(0x500 + bucket);
        return const fz.OutcomePass();
      });
      expect(report.crashes, isEmpty);
      expect(report.iterations, options.maxIterations);
      expect(accepted > 0, isTrue, reason: 'valid reducer traces were reached');
      expect(refused > 0, isTrue, reason: 'reducer refusal paths were reached');
      expect(buckets[0] > 0, isTrue,
          reason: 'decoder short-input refusal reached');
      expect(buckets[3] > 0, isTrue, reason: 'long accepted trace reached');
      expect(invocations > 0, isTrue);
    });
  });
}
