/// Mirrors of the reference `visitor` tests.
///
/// `u64::MAX` is expressed as `-1` (identical bits — Dart int
/// literals cannot exceed int64).
library;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

/// Trivial recording visitor used to assert on what was visited.
class _RecordingVisitor implements ValueVisitor {
  final seen = <int>[];

  @override
  void visitValue(int raw) {
    seen.add(raw);
  }
}

/// Recording root visitor for tests.
class _RecordingRootVisitor implements RootVisitor {
  final seen = <int>[];

  @override
  void visitRoot(RootSlot location) {
    seen.add(location.value);
  }
}

void main() {
  group('visitor', () {
    test('value visitor records each call', () {
      final v = _RecordingVisitor();
      v.visitValue(0xDEADBEEF);
      v.visitValue(42);
      v.visitValue(-1); // same bits as u64::MAX
      expect(v.seen, equals([0xDEADBEEF, 42, -1]));
    });

    test('value visitor works through abstract reference', () {
      // The reference checks trait object-safety; every Dart call
      // is already dynamically dispatched.
      final v = _RecordingVisitor();
      final ValueVisitor dynV = v;
      dynV.visitValue(7);
      expect(v.seen, equals([7]));
    });

    test('root visitor reads through slot', () {
      final v = _RecordingRootVisitor();
      final slot1 = RootSlot(42);
      final slot2 = RootSlot(0xCAFE);
      v.visitRoot(slot1);
      v.visitRoot(slot2);
      expect(v.seen, equals([42, 0xCAFE]));
    });

    test('root visitor can forward via write', () {
      // Sketch a minimal copying-style use: read, then overwrite.
      final v = _ForwardingVisitor();
      final slot = RootSlot(99);
      v.visitRoot(slot);
      expect(slot.value, equals(100));
    });

    test('root visitor works through abstract reference', () {
      final v = _RecordingRootVisitor();
      final RootVisitor dynV = v;
      final slot = RootSlot(5);
      dynV.visitRoot(slot);
      expect(v.seen, equals([5]));
    });
  });
}

class _ForwardingVisitor implements RootVisitor {
  @override
  void visitRoot(RootSlot location) {
    final old = location.value;
    location.value = old + 1; // pretend "forward"
  }
}
