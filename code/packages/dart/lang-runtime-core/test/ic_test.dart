/// Mirrors of the reference `ic` tests.
///
/// Skipped (unrepresentable — Rust memory layout has no Dart
/// meaning): `ic_id_is_repr_transparent_size_4`.
library;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

/// A tiny entry shape for tests — pretend we're Lispy
/// (type_tag, handler).
class LispyICEntry {
  const LispyICEntry({required this.typeTag, required this.handler});

  final int typeTag;
  final int handler;

  @override
  bool operator ==(Object other) =>
      other is LispyICEntry &&
      other.typeTag == typeTag &&
      other.handler == handler;

  @override
  int get hashCode => Object.hash(typeTag, handler);
}

LispyICEntry _entry(int t, int h) => LispyICEntry(typeTag: t, handler: h);

/// Test invalidator records calls instead of touching real state.
class _RecordingInvalidator implements ICInvalidator {
  final invalidatedIcs = <ICId>[];
  final invalidatedClasses = <ClassId>[];

  @override
  void invalidateIc(ICId ic) {
    invalidatedIcs.add(ic);
  }

  @override
  void invalidateClass(ClassId cls) {
    invalidatedClasses.add(cls);
  }
}

void main() {
  group('ic', () {
    test('fresh cache is uninit and empty', () {
      final ic = InlineCache<LispyICEntry>();
      expect(ic.state, equals(ICState.Uninit));
      expect(ic.isEmpty, isTrue);
      expect(ic.length, equals(0));
    });

    test('first record advances to monomorphic', () {
      final ic = InlineCache<LispyICEntry>();
      expect(ic.record(_entry(1, 0xAAA)), isTrue);
      expect(ic.state, equals(ICState.Monomorphic));
      expect(ic.length, equals(1));
    });

    test('second distinct record advances to polymorphic', () {
      final ic = InlineCache<LispyICEntry>();
      ic.record(_entry(1, 0xAAA));
      expect(ic.record(_entry(2, 0xBBB)), isTrue);
      expect(ic.state, equals(ICState.Polymorphic));
      expect(ic.length, equals(2));
    });

    test('fills to max then one more promotes to mega', () {
      final ic = InlineCache<LispyICEntry>();
      for (var i = 0; i < maxPicEntries; i++) {
        expect(ic.record(_entry(i, i)), isTrue);
      }
      expect(ic.state, equals(ICState.Polymorphic));
      expect(ic.length, equals(maxPicEntries));
      // One more push hits the mega path:
      expect(ic.record(_entry(99, 0)), isFalse);
      expect(ic.state, equals(ICState.Megamorphic));
    });

    test('megamorphic cache drops further records', () {
      final ic = InlineCache<LispyICEntry>();
      for (var i = 0; i <= maxPicEntries; i++) {
        ic.record(_entry(i, i));
      }
      expect(ic.state, equals(ICState.Megamorphic));
      expect(ic.record(_entry(100, 0)), isFalse);
      expect(ic.state, equals(ICState.Megamorphic));
    });

    test('invalidate resets state and entries', () {
      final ic = InlineCache<LispyICEntry>();
      ic.record(_entry(1, 0xAAA));
      ic.noteHit();
      ic.noteHit();
      ic.invalidate();
      expect(ic.state, equals(ICState.Uninit));
      expect(ic.isEmpty, isTrue);
      expect(ic.hitCount, equals(0));
    });

    test('note hit and miss count up', () {
      // The reference presets 2³²−1 to check saturation; the
      // counters are private here, so this pins the increment path
      // (saturation is structural via min()).
      final ic = InlineCache<LispyICEntry>();
      ic.noteHit();
      ic.noteHit();
      ic.noteMiss();
      expect(ic.hitCount, equals(2));
      expect(ic.missCount, equals(1));
    });

    test('ic state is warm for mono and poly', () {
      expect(ICState.Uninit.isWarm(), isFalse);
      expect(ICState.Monomorphic.isWarm(), isTrue);
      expect(ICState.Polymorphic.isWarm(), isTrue);
      expect(ICState.Megamorphic.isWarm(), isFalse);
    });

    test('ic id and class id display', () {
      expect(const ICId(7).toString(), equals('ic#7'));
      expect(const ClassId(42).toString(), equals('cls#42'));
    });

    test('ic invalidator dispatches dynamically', () {
      // The reference checks trait object-safety; every Dart call
      // is already dynamically dispatched, so this drives the
      // interface through an abstract-typed reference.
      final inv = _RecordingInvalidator();
      final ICInvalidator dynInv = inv;
      dynInv.invalidateIc(const ICId(3));
      dynInv.invalidateClass(const ClassId(7));
      expect(inv.invalidatedIcs, equals([const ICId(3)]));
      expect(inv.invalidatedClasses, equals([const ClassId(7)]));
    });

    test('cache default is uninit', () {
      // The Dart constructor is the default.
      final ic = InlineCache<LispyICEntry>();
      expect(ic.state, equals(ICState.Uninit));
    });

    test('identically driven caches agree', () {
      // The reference clones one cache; Dart shares by reference,
      // so this drives two caches identically and compares the
      // observable state field by field.
      InlineCache<LispyICEntry> drive() {
        final ic = InlineCache<LispyICEntry>();
        ic.record(_entry(1, 0xAAA));
        return ic;
      }

      final a = drive();
      final b = drive();
      expect(a.state, equals(b.state));
      expect(a.entries[0], equals(b.entries[0]));
      expect(a.hitCount, equals(b.hitCount));
      expect(a.missCount, equals(b.missCount));
      expect(a.length, equals(b.length));
    });
  });
}
