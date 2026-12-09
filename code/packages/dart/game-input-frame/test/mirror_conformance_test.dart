/// Behavioral mirrors of `tests/conformance.rs`: the 21-vector
/// independent corpus replay plus the three semantic mutants.
library;

import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:test/test.dart';

import 'corpus.dart' as corpus;
import 'support.dart' as s;

bool _matchesWith(
  corpus.CorpusCase kase,
  Object? Function(InputState, BigInt, List<ActionChange>) reducer,
) {
  final got = reducer(kase.previous, kase.tick, kase.changes);
  if (kase.expectedFrame != null) {
    return got == kase.expectedFrame;
  } else {
    return got == kase.expectedError;
  }
}

void main() {
  group('mirrors conformance', () {
    test('every independent case matches the public reducer', () {
      for (final kase in corpus.loadCorpus()) {
        expect(
          _matchesWith(kase, s.tryReduce),
          isTrue,
          reason: 'case ${kase.id} diverged',
        );
      }
    });

    test('same case comparison rejects three named semantic mutants', () {
      final all = corpus.loadCorpus();
      final tap = all.firstWhere(
        (kase) => kase.id == 'same_tick_tap_sets_both_edges',
      );
      final highBit = all.firstWhere(
        (kase) => kase.id == 'button_slot_63_and_full_width_tick',
      );

      // A reducer that refuses every input fails on this successful case.
      expect(
        _matchesWith(tap, (p, t, c) => FrameError.tooManyChanges),
        isFalse,
      );

      // This endpoint-only mutant deliberately forgets the down/up pulse.
      Object? endpointMutant(
        InputState previous,
        BigInt tick,
        List<ActionChange> changes,
      ) {
        final got = s.tryReduce(previous, tick, changes);
        if (got is! ActionFrame) {
          return got;
        }
        return ActionFrame(
          playerId: got.playerId,
          tick: got.tick,
          heldButtons: got.heldButtons,
          pressedButtons: got.heldButtons & ~previous.heldButtons,
          releasedButtons: previous.heldButtons & ~got.heldButtons,
          axes: List.of(got.axes),
        );
      }

      expect(_matchesWith(tap, endpointMutant), isFalse);

      // This mask-width mutant drops the most significant public action slot.
      Object? widthMutant(
        InputState previous,
        BigInt tick,
        List<ActionChange> changes,
      ) {
        final got = s.tryReduce(previous, tick, changes);
        if (got is! ActionFrame) {
          return got;
        }
        final keep = s.u64max >> 1;
        return ActionFrame(
          playerId: got.playerId,
          tick: got.tick,
          heldButtons: got.heldButtons & keep,
          pressedButtons: got.pressedButtons & keep,
          releasedButtons: got.releasedButtons & keep,
          axes: List.of(got.axes),
        );
      }

      expect(_matchesWith(highBit, widthMutant), isFalse);
    });
  });
}
