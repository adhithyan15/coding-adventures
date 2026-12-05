/// Mirrors of the reference `deopt` tests.
library;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

RegisterEntry _entry(String name, NativeLocation loc, BoxedReprToken repr) =>
    RegisterEntry(
      irName: name,
      location: loc,
      repr: repr,
      speculatedTypeTag: null,
    );

void main() {
  group('deopt', () {
    test('fresh descriptor has no registers', () {
      final d = FrameDescriptor(7);
      expect(d.irIndex, equals(7));
      expect(d.registers, isEmpty);
    });

    test('with register chains', () {
      final d = FrameDescriptor(3)
          .withRegister(_entry('a', const Register(0), const I64Unboxed()))
          .withRegister(_entry('b', const StackSlot(-8), const BoxedRef()));
      expect(d.registers.length, equals(2));
      expect(d.registers[0].irName, equals('a'));
      expect(d.registers[1].irName, equals('b'));
    });

    test('native location register carries index', () {
      const l = Register(15);
      expect(l, isA<Register>());
      expect(l.index, equals(15));
    });

    test('native location stack slot supports negative offset', () {
      // System V x86_64 uses negative offsets below FP for
      // local variables; this must round-trip cleanly.
      const l = StackSlot(-32);
      expect(l, isA<StackSlot>());
      expect(l.offset, equals(-32));
    });

    test('native location constant carries u64', () {
      // 0xCAFEBABEDEADBEEF exceeds int64; same bits as signed.
      final big =
          BigInt.parse('CAFEBABEDEADBEEF', radix: 16).toSigned(64).toInt();
      final l = Constant(big);
      expect(l, isA<Constant>());
      expect(l.value, equals(big));
    });

    test('inlined single is not inlined', () {
      final d = InlinedDeoptDescriptor.single(FrameDescriptor(0));
      expect(d.frames.length, equals(1));
      expect(d.isInlined(), isFalse);
    });

    test('inlined with multiple frames is inlined', () {
      final d = InlinedDeoptDescriptor(frames: [
        FrameDescriptor(0),
        FrameDescriptor(5),
      ]);
      expect(d.isInlined(), isTrue);
    });

    test('deopt anchor display includes id', () {
      expect(const DeoptAnchor(42).toString(), equals('anchor#42'));
    });

    test('register entry round trips speculated type tag', () {
      final e = _entry('x', const Register(2), const I64Unboxed());
      e.speculatedTypeTag = 7;
      expect(e.speculatedTypeTag, equals(7));
    });

    test('register entry with derived ptr repr', () {
      final e = _entry(
        'cdr',
        const Register(3),
        const DerivedPtr(baseRegister: 5, offset: 8),
      );
      final repr = e.repr;
      expect(repr, isA<DerivedPtr>());
      expect((repr as DerivedPtr).baseRegister, equals(5));
      expect(repr.offset, equals(8));
    });
  });
}
