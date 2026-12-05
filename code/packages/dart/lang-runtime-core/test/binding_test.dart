/// Mirrors of the reference `binding` tests, including the test binding.
///
/// Skipped (unrepresentable — Rust memory layout has no Dart
/// meaning): `value_size_assertion_holds`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

/// A toy `Value`: tagged i64 where the low 3 bits discriminate
/// int / bool / nil / heap-handle.
class TestValue {
  const TestValue(this.bits);

  factory TestValue.int(int n) => TestValue((n << 3) | _tagInt);
  factory TestValue.nil() => const TestValue(_tagNil);
  factory TestValue.b(bool v) => TestValue(v ? _tagTrue : _tagFalse);

  final int bits;

  int get tag => bits & 0x07;

  @override
  bool operator ==(Object other) => other is TestValue && other.bits == bits;

  @override
  int get hashCode => bits.hashCode;
}

const int _tagInt = 0x00;
const int _tagNil = 0x01;
const int _tagFalse = 0x03;
const int _tagTrue = 0x05;

/// A toy `ClassRef` enum.
enum TestClass { int, nil, bool, cons }

/// A toy IC entry — keyed on the integer tag.
class TestICEntry {
  const TestICEntry({required this.tag, required this.target});

  final int tag;
  final int target;

  @override
  bool operator ==(Object other) =>
      other is TestICEntry && other.tag == tag && other.target == target;

  @override
  int get hashCode => Object.hash(tag, target);
}

/// The actual test binding.
class TestBinding extends LangBinding<TestValue, TestClass, TestICEntry> {
  const TestBinding();

  @override
  String get languageName => 'test';

  @override
  int typeTag(TestValue v) => v.tag;

  @override
  TestClass? classOf(TestValue v) {
    switch (v.tag) {
      case _tagInt:
        return TestClass.int;
      case _tagNil:
        return TestClass.nil;
      case _tagFalse:
      case _tagTrue:
        return TestClass.bool;
      default:
        return null;
    }
  }

  @override
  bool isTruthy(TestValue v) {
    // Scheme rule: only #f and nil are false.
    final tag = v.tag;
    return tag != _tagFalse && tag != _tagNil;
  }

  @override
  bool equal(TestValue a, TestValue b) => a == b;

  @override
  bool identical(TestValue a, TestValue b) => a.bits == b.bits;

  @override
  int hash(TestValue v) => v.bits;

  @override
  void traceObject(ObjectHeader h, ValueVisitor vis) {
    // Test binding has no heap objects (everything is
    // immediate), so trace is a no-op.
  }

  @override
  void traceValue(TestValue v, ValueVisitor vis) {
    // Same reason — immediates only.
  }

  @override
  TestValue applyCallable(TestValue callable, List<TestValue> args,
          DispatchCx<LangBinding<TestValue, TestClass, TestICEntry>> cx) =>
      throw const NotCallable();

  @override
  TestValue sendMessage(
          TestValue receiver,
          SymbolId selector,
          List<TestValue> args,
          InlineCache<TestICEntry> ic,
          DispatchCx<LangBinding<TestValue, TestClass, TestICEntry>> cx) =>
      throw const NoSuchMethod(selector: SymbolId.none);

  @override
  TestValue loadProperty(
          TestValue obj, SymbolId key, InlineCache<TestICEntry> ic) =>
      throw const NoSuchProperty(key: SymbolId.none);

  @override
  void storeProperty(TestValue obj, SymbolId key, TestValue val,
          InlineCache<TestICEntry> ic) =>
      throw const NoSuchProperty(key: SymbolId.none);

  @override
  BuiltinFn<TestValue>? resolveBuiltin(String name) {
    if (name == 'identity') {
      return _testIdentity;
    }
    return null;
  }

  @override
  TestValue materializeValue(BoxedReprToken repr, int raw) {
    if (repr is BoxedRef) {
      return TestValue(raw);
    }
    if (repr is I64Unboxed) {
      // Dart ints already wrap mod 2^64 like the reference cast.
      return TestValue.int(raw);
    }
    if (repr is BoolUnboxed) {
      return TestValue.b(raw & 1 != 0);
    }
    if (repr is F64Unboxed) {
      // Test binding has no float type; fold into an int.
      return TestValue.int(_saturatingDoubleToInt(_bitsToDouble(raw)));
    }
    // DerivedPtr resolved by the runtime before this call; the test
    // binding has nothing to re-box.
    return TestValue.nil();
  }

  @override
  (BoxedReprToken, int) boxValue(TestValue value) =>
      (const BoxedRef(), value.bits);
}

TestValue _testIdentity(List<TestValue> args) =>
    args.isEmpty ? TestValue.nil() : args.first;

/// Convert raw bits to a double.
double _bitsToDouble(int bits) {
  final data = ByteData(8)..setInt64(0, bits);
  return data.getFloat64(0);
}

/// Truncating double→int with Rust `as` saturation semantics
/// (NaN→0, overflow→MIN/MAX).
int _saturatingDoubleToInt(double v) {
  if (v.isNaN) {
    return 0;
  }
  if (v >= 9223372036854775808.0) {
    return 9223372036854775807;
  }
  if (v < -9223372036854775808.0) {
    return -9223372036854775808;
  }
  return v.toInt();
}

void main() {
  const binding = TestBinding();

  group('binding', () {
    test('type tag distinguishes immediates', () {
      expect(binding.typeTag(TestValue.int(42)), equals(_tagInt));
      expect(binding.typeTag(TestValue.nil()), equals(_tagNil));
      expect(binding.typeTag(TestValue.b(true)), equals(_tagTrue));
      expect(binding.typeTag(TestValue.b(false)), equals(_tagFalse));
    });

    test('class of returns some for immediates', () {
      expect(binding.classOf(TestValue.int(0)), equals(TestClass.int));
      expect(binding.classOf(TestValue.nil()), equals(TestClass.nil));
    });

    test('is truthy follows scheme semantics', () {
      expect(binding.isTruthy(TestValue.int(0)), isTrue); // 0 is true
      expect(binding.isTruthy(TestValue.int(1)), isTrue);
      expect(binding.isTruthy(TestValue.b(true)), isTrue);
      expect(binding.isTruthy(TestValue.b(false)), isFalse);
      expect(binding.isTruthy(TestValue.nil()), isFalse);
    });

    test('equal is value equality', () {
      expect(binding.equal(TestValue.int(7), TestValue.int(7)), isTrue);
      expect(binding.equal(TestValue.int(7), TestValue.int(8)), isFalse);
      expect(binding.equal(TestValue.nil(), TestValue.nil()), isTrue);
    });

    test('identical uses bitwise equality', () {
      expect(binding.identical(TestValue.int(5), TestValue.int(5)), isTrue);
      expect(binding.identical(TestValue.int(5), TestValue.int(6)), isFalse);
    });

    test('hash is deterministic', () {
      expect(binding.hash(TestValue.int(99)),
          equals(binding.hash(TestValue.int(99))));
    });

    test('dispatch methods return errors for unsupported ops', () {
      final cx = DispatchCx<TestBinding>.forTest();
      final ic = InlineCache<TestICEntry>();
      final v = TestValue.int(0);

      expect(
          () => binding.applyCallable(v, [], cx), throwsA(isA<NotCallable>()));
      expect(() => binding.sendMessage(v, const SymbolId(1), [], ic, cx),
          throwsA(isA<NoSuchMethod>()));
      expect(() => binding.loadProperty(v, const SymbolId(1), ic),
          throwsA(isA<NoSuchProperty>()));
      expect(() => binding.storeProperty(v, const SymbolId(1), v, ic),
          throwsA(isA<NoSuchProperty>()));
    });

    test('resolve builtin returns known handler', () {
      final f = binding.resolveBuiltin('identity');
      expect(f, isNotNull);
      final v = TestValue.int(7);
      expect(f!([v]), equals(v));
    });

    test('resolve builtin returns none for unknown', () {
      expect(binding.resolveBuiltin('does_not_exist'), isNull);
    });

    test('materialize value round trips boxed ref', () {
      final v = TestValue.int(42);
      final (_, bits) = binding.boxValue(v);
      final rt = binding.materializeValue(const BoxedRef(), bits);
      expect(rt, equals(v));
    });

    test('materialize value handles unboxed i64', () {
      final v = binding.materializeValue(const I64Unboxed(), 42);
      expect(v, equals(TestValue.int(42)));
    });

    test('materialize value handles unboxed bool', () {
      expect(binding.materializeValue(const BoolUnboxed(), 1),
          equals(TestValue.b(true)));
      expect(binding.materializeValue(const BoolUnboxed(), 0),
          equals(TestValue.b(false)));
    });

    test('materialize frame walks descriptor', () {
      final descriptor = FrameDescriptor(3)
          .withRegister(RegisterEntry(
            irName: 'a',
            location: const Register(0),
            repr: const I64Unboxed(),
            speculatedTypeTag: null,
          ))
          .withRegister(RegisterEntry(
            irName: 'b',
            location: const Register(1),
            repr: const BoolUnboxed(),
            speculatedTypeTag: null,
          ));

      // Stub native-read: register 0 holds 99, register 1 holds 1.
      int read(NativeLocation loc) {
        if (loc is Register && loc.index == 0) {
          return 99;
        }
        if (loc is Register && loc.index == 1) {
          return 1;
        }
        return 0;
      }

      final frame = binding.materializeFrame(descriptor, read);
      expect(frame.length, equals(2));
      expect(frame[0].$1, equals('a'));
      expect(frame[0].$2, equals(TestValue.int(99)));
      expect(frame[1].$1, equals('b'));
      expect(frame[1].$2, equals(TestValue.b(true)));
    });

    test('invalidate ics default is no op', () {
      final inv = _CountingInvalidator();
      binding.invalidateIcs(inv);
      expect(inv.calls, equals(0),
          reason: 'default impl must not invoke the invalidator');
    });

    test('dispatch cx is constructible for tests', () {
      // Proves the test ctor exists; also pins its display.
      final cx = DispatchCx<TestBinding>.forTest();
      expect(cx.toString(), equals('DispatchCx {…}'));
    });

    test('language name is set', () {
      expect(binding.languageName, equals('test'));
    });
  });
}

class _CountingInvalidator implements ICInvalidator {
  int calls = 0;

  @override
  void invalidateIc(ICId ic) {
    calls++;
  }

  @override
  void invalidateClass(ClassId cls) {
    calls++;
  }
}
