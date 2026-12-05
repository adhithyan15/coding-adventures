/// Property tests for `coding_adventures_lang_runtime_core`,
/// using the in-lane `pbt` package: IC state-machine model
/// agreement, id ordering laws, header flag laws, frame
/// materialisation model agreement, and error display laws — all
/// with fixed seeds.
library;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

import 'binding_test.dart' as mock;

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _u32() => Gen.integer(BigInt.zero, BigInt.from(0xFFFFFFFF));

Gen<BigInt> _smallInt() => Gen.integer(BigInt.from(-99), BigInt.from(999));

void main() {
  group('properties', () {
    test('ic follows the state machine model', () {
      // Random op sequences: 0 = record, 1 = invalidate, 2 = hit,
      // 3 = miss. The model tracks count/mega/counters directly.
      final gen = Gen.list(0, 12, Gen.integer(BigInt.zero, BigInt.from(3)));
      _check(
        'ic model',
        checkProperty<List<BigInt>>(
          BigInt.from(4401),
          PbtOptions(numTests: 300, seed: BigInt.from(4401)),
          (rng) => gen.sample(rng),
          (ops) {
            final ic = InlineCache<int>();
            var count = 0;
            var mega = false;
            var hits = 0;
            var misses = 0;
            for (final op in ops) {
              switch (op.toInt()) {
                case 0:
                  final installed = ic.record(1);
                  if (mega) {
                    if (installed) {
                      return false;
                    }
                  } else if (count < maxPicEntries) {
                    if (!installed) {
                      return false;
                    }
                    count++;
                  } else {
                    if (installed) {
                      return false;
                    }
                    mega = true;
                  }
                case 1:
                  ic.invalidate();
                  count = 0;
                  mega = false;
                  hits = 0;
                  misses = 0;
                case 2:
                  ic.noteHit();
                  hits++;
                default:
                  ic.noteMiss();
                  misses++;
              }
              final wantState = mega
                  ? ICState.Megamorphic
                  : count == 0
                      ? ICState.Uninit
                      : count == 1
                          ? ICState.Monomorphic
                          : ICState.Polymorphic;
              if (ic.state != wantState ||
                  ic.length != count ||
                  ic.isEmpty != (count == 0) ||
                  ic.hitCount != hits ||
                  ic.missCount != misses) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('id ordering laws hold', () {
      final gen = Gen.tuple2(_u32(), _u32());
      _check(
        'id order',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(4402),
          PbtOptions(numTests: 300, seed: BigInt.from(4402)),
          (rng) => gen.sample(rng),
          (t) {
            final a = t.$1.toInt(), b = t.$2.toInt();
            final sa = SymbolId(a), sb = SymbolId(b);
            if ((sa.compareTo(sb) < 0) != (a < b) ||
                (sa == sb) != (a == b) ||
                (sa <= sb) != (a <= b) ||
                (sa > sb) != (a > b) ||
                (sa >= sb) != (a >= b)) {
              return false;
            }
            final ia = ICId(a), ib = ICId(b);
            if ((ia.compareTo(ib) < 0) != (a < b) || (ia == ib) != (a == b)) {
              return false;
            }
            final ca = ClassId(a), cb = ClassId(b);
            if ((ca.compareTo(cb) < 0) != (a < b) || (ca == cb) != (a == b)) {
              return false;
            }
            final da = DeoptAnchor(a), db = DeoptAnchor(b);
            if ((da.compareTo(db) < 0) != (a < b) || (da == db) != (a == b)) {
              return false;
            }
            return sa.toString() == 'sym#$a' &&
                ia.toString() == 'ic#$a' &&
                ca.toString() == 'cls#$a' &&
                da.toString() == 'anchor#$a';
          },
        ),
      );
    });

    test('header flag laws hold', () {
      final gen = Gen.tuple3(_u32(), _u32(), _u32());
      _check(
        'flag laws',
        checkProperty<(BigInt, BigInt, BigInt)>(
          BigInt.from(4403),
          PbtOptions(numTests: 300, seed: BigInt.from(4403)),
          (rng) => gen.sample(rng),
          (t) {
            final h = ObjectHeader(
                classOrKind: t.$1.toInt(), sizeBytes: t.$2.toInt());
            if (h.gcWord != 0 || h.flags != 0) {
              return false;
            }
            final word = t.$3.toInt();
            h.flags |= word;
            // Every set bit reads back; no others do.
            for (var bit = 0; bit < 32; bit++) {
              final mask = 1 << bit;
              if (h.hasFlag(mask) != (word & mask != 0)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('materialize frame matches the model', () {
      // Random descriptors with random reprs; the stub read returns
      // the slot index scaled; recompute expected values directly.
      final gen = Gen.list(
          0,
          4,
          Gen.tuple2(
            Gen.integer(BigInt.zero, BigInt.from(2)),
            Gen.integer(BigInt.zero, BigInt.from(4)),
          ));
      _check(
        'frame model',
        checkProperty<List<(BigInt, BigInt)>>(
          BigInt.from(4404),
          PbtOptions(numTests: 300, seed: BigInt.from(4404)),
          (rng) => gen.sample(rng),
          (rows) {
            const binding = mock.TestBinding();
            final descriptor = FrameDescriptor(0);
            for (final (kind, slot) in rows) {
              final BoxedReprToken repr;
              switch (kind.toInt()) {
                case 0:
                  repr = const BoxedRef();
                case 1:
                  repr = const I64Unboxed();
                default:
                  repr = const BoolUnboxed();
              }
              descriptor.withRegister(RegisterEntry(
                irName: 'v${slot.toInt()}',
                location: Register(slot.toInt()),
                repr: repr,
                speculatedTypeTag: null,
              ));
            }
            int read(NativeLocation loc) =>
                loc is Register ? loc.index * 10 + 1 : 0;
            final frame = binding.materializeFrame(descriptor, read);
            if (frame.length != rows.length) {
              return false;
            }
            for (var i = 0; i < rows.length; i++) {
              final (kind, slot) = rows[i];
              final raw = slot.toInt() * 10 + 1;
              mock.TestValue want;
              switch (kind.toInt()) {
                case 0:
                  want = mock.TestValue(raw);
                case 1:
                  want = mock.TestValue.int(raw);
                default:
                  want = mock.TestValue.b(raw & 1 != 0);
              }
              if (frame[i].$1 != 'v${slot.toInt()}' || frame[i].$2 != want) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('error displays are distinct and non-empty', () {
      final gen = Gen.tuple2(_u32(), _smallInt());
      _check(
        'error displays',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(4405),
          PbtOptions(numTests: 200, seed: BigInt.from(4405)),
          (rng) => gen.sample(rng),
          (t) {
            final id = SymbolId(t.$1.toInt());
            final msg = 'm${t.$2.toInt()}';
            final displays = [
              const NotCallable().toString(),
              NoSuchMethod(selector: id).toString(),
              NoSuchProperty(key: id).toString(),
              TypeError(msg).toString(),
              Custom(msg).toString(),
              const Trap(kind: 'Trap.Bounds').toString(),
            ];
            if (displays.any((d) => d.isEmpty)) {
              return false;
            }
            // Distinct variants (method vs property share the id but
            // differ in prose).
            if (displays.toSet().length != displays.length) {
              return false;
            }
            return displays[1].contains('sym#') &&
                displays[2].contains('sym#') &&
                displays[3].contains(msg) &&
                displays[4] == msg &&
                displays[5].contains('Trap.Bounds');
          },
        ),
      );
    });
  });
}
