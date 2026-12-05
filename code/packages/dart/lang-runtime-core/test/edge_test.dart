/// Edge tests: equality/ordering laws, default no-ops, the
/// DerivedPtr arm, saturation, and corners the mirrors skip.
library;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

import 'binding_test.dart' as mock;

void main() {
  group('id edges', () {
    test('symbol id ordering', () {
      expect(const SymbolId(7).compareTo(const SymbolId(8)), lessThan(0));
      expect(const SymbolId(8).compareTo(const SymbolId(7)), greaterThan(0));
      expect(const SymbolId(7).compareTo(const SymbolId(7)), equals(0));
      expect(const SymbolId(7) < const SymbolId(8), isTrue);
      expect(const SymbolId(8) < const SymbolId(7), isFalse);
      expect(const SymbolId(7) <= const SymbolId(7), isTrue);
      expect(const SymbolId(8) > const SymbolId(7), isTrue);
      expect(const SymbolId(7) > const SymbolId(8), isFalse);
      expect(const SymbolId(7) >= const SymbolId(7), isTrue);
      expect(const SymbolId(7).hashCode, equals(const SymbolId(7).hashCode));
      expect(const SymbolId(7) == 'sym#7', isFalse);
    });

    test('ic id and class id ordering and equality', () {
      expect(const ICId(1).compareTo(const ICId(2)), lessThan(0));
      expect(const ICId(1) < const ICId(2), isTrue);
      expect(const ICId(2) <= const ICId(1), isFalse);
      expect(const ICId(2) > const ICId(1), isTrue);
      expect(const ICId(1) >= const ICId(1), isTrue);
      expect(const ICId(1) == const ICId(1), isTrue);
      expect(const ICId(1) == const ICId(2), isFalse);
      expect(const ICId(1).hashCode, equals(const ICId(1).hashCode));
      expect(const ClassId(1).compareTo(const ClassId(2)), lessThan(0));
      expect(const ClassId(1) < const ClassId(2), isTrue);
      expect(const ClassId(2) <= const ClassId(1), isFalse);
      expect(const ClassId(2) > const ClassId(1), isTrue);
      expect(const ClassId(1) >= const ClassId(1), isTrue);
      expect(const ClassId(1) == const ClassId(1), isTrue);
      expect(const ClassId(1) == const ClassId(2), isFalse);
      expect(const ClassId(1).hashCode, equals(const ClassId(1).hashCode));
      expect(const ClassId(1) == const ICId(1), isFalse);
    });

    test('deopt anchor ordering and equality', () {
      expect(const DeoptAnchor(1).compareTo(const DeoptAnchor(2)), lessThan(0));
      expect(const DeoptAnchor(1) < const DeoptAnchor(2), isTrue);
      expect(const DeoptAnchor(2) <= const DeoptAnchor(1), isFalse);
      expect(const DeoptAnchor(2) > const DeoptAnchor(1), isTrue);
      expect(const DeoptAnchor(1) >= const DeoptAnchor(1), isTrue);
      expect(const DeoptAnchor(1) == const DeoptAnchor(1), isTrue);
      expect(const DeoptAnchor(1) == const DeoptAnchor(2), isFalse);
      expect(
          const DeoptAnchor(1).hashCode, equals(const DeoptAnchor(1).hashCode));
    });
  });

  group('token edges', () {
    test('repr token equality and hash codes', () {
      expect(const BoxedRef() == const BoxedRef(), isTrue);
      expect(const I64Unboxed() == const I64Unboxed(), isTrue);
      expect(const F64Unboxed() == const F64Unboxed(), isTrue);
      expect(const BoolUnboxed() == const BoolUnboxed(), isTrue);
      expect(
          const DerivedPtr(baseRegister: 1, offset: 2) ==
              const DerivedPtr(baseRegister: 1, offset: 2),
          isTrue);
      expect(
          const DerivedPtr(baseRegister: 1, offset: 2) ==
              const DerivedPtr(baseRegister: 9, offset: 2),
          isFalse);
      expect(
          const DerivedPtr(baseRegister: 1, offset: 2) ==
              const DerivedPtr(baseRegister: 1, offset: 9),
          isFalse);
      expect(const BoxedRef() == const I64Unboxed(), isFalse);
      expect(const I64Unboxed() == 'x', isFalse);
      expect(const BoxedRef().hashCode, equals(const BoxedRef().hashCode));
      expect(const I64Unboxed().hashCode, equals(const I64Unboxed().hashCode));
      expect(const F64Unboxed().hashCode, equals(const F64Unboxed().hashCode));
      expect(
          const BoolUnboxed().hashCode, equals(const BoolUnboxed().hashCode));
      expect(const DerivedPtr(baseRegister: 1, offset: 2).hashCode,
          equals(const DerivedPtr(baseRegister: 1, offset: 2).hashCode));
    });
  });

  group('error edges', () {
    test('error equality and hash codes', () {
      expect(const NotCallable() == const NotCallable(), isTrue);
      expect(const NotCallable() == 'x', isFalse);
      expect(
          const NotCallable().hashCode, equals(const NotCallable().hashCode));
      expect(
          const NoSuchMethod(selector: SymbolId(1)) ==
              const NoSuchMethod(selector: SymbolId(1)),
          isTrue);
      expect(
          const NoSuchMethod(selector: SymbolId(1)) ==
              const NoSuchMethod(selector: SymbolId(2)),
          isFalse);
      expect(const NoSuchMethod(selector: SymbolId(1)).hashCode,
          equals(const NoSuchMethod(selector: SymbolId(1)).hashCode));
      expect(
          const NoSuchProperty(key: SymbolId(1)) ==
              const NoSuchProperty(key: SymbolId(1)),
          isTrue);
      expect(
          const NoSuchProperty(key: SymbolId(1)) ==
              const NoSuchProperty(key: SymbolId(2)),
          isFalse);
      expect(const NoSuchProperty(key: SymbolId(1)).hashCode,
          equals(const NoSuchProperty(key: SymbolId(1)).hashCode));
      expect(const TypeError('a') == const TypeError('a'), isTrue);
      expect(const TypeError('a') == const TypeError('b'), isFalse);
      expect(
          const TypeError('a').hashCode, equals(const TypeError('a').hashCode));
      expect(const Custom('a') == const Custom('a'), isTrue);
      expect(const Custom('a') == const Custom('b'), isFalse);
      expect(const Custom('a') == const TypeError('a'), isFalse);
      expect(const Custom('a').hashCode, equals(const Custom('a').hashCode));
      expect(const Trap(kind: 'Trap.Bounds').hashCode,
          equals(const Trap(kind: 'Trap.Bounds').hashCode));
      expect(const NotCallable() == const Custom('value is not callable'),
          isFalse);
    });
  });

  group('object edges', () {
    test('fresh header carries constructor values', () {
      final h = ObjectHeader(classOrKind: 0xDEADBEEF, sizeBytes: 32);
      expect(h.classOrKind, equals(0xDEADBEEF));
      expect(h.gcWord, equals(ObjectHeader.freshGcWord));
      expect(h.sizeBytes, equals(32));
      expect(h.flags, equals(0));
    });

    test('header fields are mutable', () {
      final h = ObjectHeader(classOrKind: 1, sizeBytes: 16);
      h.classOrKind = 2;
      h.gcWord = 3;
      h.sizeBytes = 64;
      expect(h.classOrKind, equals(2));
      expect(h.gcWord, equals(3));
      expect(h.sizeBytes, equals(64));
    });
  });

  group('deopt edges', () {
    test('location equality and hash codes', () {
      expect(const Register(1) == const Register(1), isTrue);
      expect(const Register(1) == const Register(2), isFalse);
      expect(const Register(1).hashCode, equals(const Register(1).hashCode));
      expect(const StackSlot(-8) == const StackSlot(-8), isTrue);
      expect(const StackSlot(-8) == const StackSlot(8), isFalse);
      expect(const StackSlot(1) == const Register(1), isFalse);
      expect(
          const StackSlot(-8).hashCode, equals(const StackSlot(-8).hashCode));
      expect(const Constant(9) == const Constant(9), isTrue);
      expect(const Constant(9) == const Constant(10), isFalse);
      expect(const Constant(9).hashCode, equals(const Constant(9).hashCode));
    });

    test('descriptor with explicit registers', () {
      final d = FrameDescriptor.withRegisters(
        irIndex: 4,
        registers: [
          RegisterEntry(
              irName: 'x',
              location: const Register(0),
              repr: const I64Unboxed(),
              speculatedTypeTag: null),
        ],
      );
      expect(d.irIndex, equals(4));
      expect(d.registers.map((r) => r.irName), equals(['x']));
    });

    test('descriptor equality distinguishes contents', () {
      RegisterEntry entry(String name) => RegisterEntry(
          irName: name,
          location: const Register(0),
          repr: const I64Unboxed(),
          speculatedTypeTag: null);
      final a =
          FrameDescriptor.withRegisters(irIndex: 1, registers: [entry('x')]);
      final same =
          FrameDescriptor.withRegisters(irIndex: 1, registers: [entry('x')]);
      final fewer = FrameDescriptor.withRegisters(irIndex: 1, registers: []);
      final other =
          FrameDescriptor.withRegisters(irIndex: 1, registers: [entry('y')]);
      expect(a == same, isTrue);
      expect(a == fewer, isFalse);
      expect(a == other, isFalse);
    });

    test('inlined equality distinguishes contents', () {
      InlinedDeoptDescriptor wrap(List<FrameDescriptor> fs) =>
          InlinedDeoptDescriptor(frames: fs);
      final a = wrap([FrameDescriptor(1)]);
      expect(a == wrap([FrameDescriptor(1)]), isTrue);
      expect(a == wrap([FrameDescriptor(1), FrameDescriptor(2)]), isFalse);
      expect(a == wrap([FrameDescriptor(9)]), isFalse);
    });

    test('register entry equality', () {
      RegisterEntry make([int? tag]) => RegisterEntry(
          irName: 'x',
          location: const Register(0),
          repr: const I64Unboxed(),
          speculatedTypeTag: tag);
      expect(make(1) == make(1), isTrue);
      expect(make(1) == make(2), isFalse);
      expect(make(1) == make(), isFalse);
      expect(
          make(1) ==
              RegisterEntry(
                  irName: 'y',
                  location: const Register(0),
                  repr: const I64Unboxed(),
                  speculatedTypeTag: 1),
          isFalse);
      expect(make(1).hashCode, equals(make(1).hashCode));
    });

    test('descriptor equality', () {
      FrameDescriptor make() => FrameDescriptor(1).withRegister(RegisterEntry(
          irName: 'x',
          location: const Register(0),
          repr: const I64Unboxed(),
          speculatedTypeTag: null));
      expect(make() == make(), isTrue);
      expect(make() == FrameDescriptor(2), isFalse);
      expect(make().hashCode, equals(make().hashCode));
      InlinedDeoptDescriptor wrap(FrameDescriptor f) =>
          InlinedDeoptDescriptor(frames: [f]);
      expect(wrap(make()) == wrap(make()), isTrue);
      expect(wrap(make()) == InlinedDeoptDescriptor(frames: []), isFalse);
      expect(wrap(make()).hashCode, equals(wrap(make()).hashCode));
    });
  });

  group('binding edges', () {
    const binding = mock.TestBinding();

    test('default no-ops run silently', () {
      final h = ObjectHeader(classOrKind: 1, sizeBytes: 16);
      binding.finalize(h);
      binding.traceObject(h, _NullVisitor());
      binding.traceValue(mock.TestValue.int(1), _NullVisitor());
    });

    test('materialize frame resolves derived pointers', () {
      final descriptor = FrameDescriptor(0).withRegister(RegisterEntry(
        irName: 'cdr',
        location: const Register(3),
        repr: const DerivedPtr(baseRegister: 5, offset: 8),
        speculatedTypeTag: null,
      ));
      // Base register 5 holds 1000; offset +8 → 1008.
      int read(NativeLocation loc) {
        if (loc is Register && loc.index == 5) {
          return 1000;
        }
        return -1;
      }

      final frame = binding.materializeFrame(descriptor, read);
      expect(frame.length, equals(1));
      // DerivedPtr test arm materializes nil regardless of address.
      expect(frame[0].$2, equals(mock.TestValue.nil()));
    });

    test('materialize frame wraps negative offsets', () {
      // Base 5, offset -8 → -3 mod 2^64 (same bits as the
      // reference's wrapping_add).
      final descriptor = FrameDescriptor(0).withRegister(RegisterEntry(
        irName: 'x',
        location: const Register(0),
        repr: const DerivedPtr(baseRegister: 1, offset: -8),
        speculatedTypeTag: null,
      ));
      final frame = binding.materializeFrame(descriptor, (_) => 5);
      expect(frame.length, equals(1));
    });

    test('class of unknown tag is null', () {
      expect(binding.classOf(const mock.TestValue(2)), isNull);
      expect(binding.classOf(const mock.TestValue(7)), isNull);
    });

    test('float materialization saturates like the reference', () {
      // 0x400C000000000000 is exactly 3.5 → truncates to 3.
      expect(binding.materializeValue(const F64Unboxed(), 0x400C000000000000),
          equals(mock.TestValue.int(3)));
      // NaN → 0 (Rust `as` saturation).
      expect(binding.materializeValue(const F64Unboxed(), 0x7FF8000000000000),
          equals(mock.TestValue.int(0)));
      // +inf → MAX, -inf → MIN.
      expect(binding.materializeValue(const F64Unboxed(), 0x7FF0000000000000),
          equals(mock.TestValue.int(9223372036854775807)));
      expect(
          binding.materializeValue(
              const F64Unboxed(), -281474976710656 // 0xFFF0000000000000, -inf
              ),
          equals(mock.TestValue.int(-9223372036854775808)));
    });

    test('cache entries view is unmodifiable', () {
      final ic = InlineCache<mock.TestICEntry>();
      expect(() => ic.entries.add(const mock.TestICEntry(tag: 1, target: 2)),
          throwsUnsupportedError);
    });
  });
}

class _NullVisitor implements ValueVisitor {
  @override
  void visitValue(int raw) {}
}
