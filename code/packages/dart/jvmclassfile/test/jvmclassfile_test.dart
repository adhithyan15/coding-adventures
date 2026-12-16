/// Reference mirrors and edge census for `coding_adventures_jvmclassfile`.
///
/// The `ref/` group transcribes the 5 Rust `#[test]`s one by one
/// (same fixtures, same vectors, same loops, strengthened to exact
/// message equality where the source uses `contains`). The `edge/`
/// groups pin every error message byte-for-byte, every parse gate
/// and resolution-precedence rule, the wide-slot layout, the full
/// modified-UTF-8 error table, the RangeError boundaries, and the
/// value semantics of every type.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_jvmclassfile/jvmclassfile.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

String hx(List<int> b) =>
    b.map((x) => x.toRadixString(16).padLeft(2, '0')).join();

bool listsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// Throws unless [fn] raises the [ClassFileFormatError] with [message].
void expectFormatError(void Function() fn, String message) {
  final want = ClassFileFormatError(message);
  try {
    fn();
  } on ClassFileFormatError catch (e) {
    expect(e == want).toBeTruthy();
    expect(e.hashCode == want.hashCode).toBeTruthy();
    expect(e.toString() == message).toBeTruthy();
    return;
  }
  throw StateError('expected $want, completed cleanly');
}

/// Throws unless [fn] raises a [RangeError].
void expectRangeError(void Function() fn) {
  try {
    fn();
  } on RangeError {
    return;
  }
  throw StateError('expected RangeError, completed cleanly');
}

// ---------------------------------------------------------------------------
// Test-only raw class assembly (the lib's pool builder is private,
// mirroring the source; these helpers hand-assemble exact bytes).
// ---------------------------------------------------------------------------

List<int> u2(int v) => [(v >> 8) & 0xFF, v & 0xFF];

List<int> u4(int v) => [
      (v >> 24) & 0xFF,
      (v >> 16) & 0xFF,
      (v >> 8) & 0xFF,
      v & 0xFF,
    ];

List<int> i4(int v) => u4(v & 0xFFFFFFFF);

List<int> i8(int v) => [for (var i = 7; i >= 0; i--) (v >> (8 * i)) & 0xFF];

List<int> f8(double v) {
  final data = ByteData(8)..setFloat64(0, v, Endian.big);
  return data.buffer.asUint8List().toList();
}

List<int> eUtf8(List<int> payload) => [1, ...u2(payload.length), ...payload];
List<int> eInt(int v) => [3, ...i4(v)];
List<int> eLong(int v) => [5, ...i8(v)];
List<int> eDouble(double v) => [6, ...f8(v)];
List<int> eClass(int n) => [7, ...u2(n)];
List<int> eString(int n) => [8, ...u2(n)];
List<int> eFieldref(int c, int n) => [9, ...u2(c), ...u2(n)];
List<int> eMethodref(int c, int n) => [10, ...u2(c), ...u2(n)];
List<int> eNat(int n, int d) => [12, ...u2(n), ...u2(d)];

/// The standard 4-entry prefix: Utf8('demo/T'), Class(1),
/// Utf8('java/lang/Object'), Class(3). thisClass is 2, super is 4.
List<List<int>> stdPrefix() => [
      eUtf8(utf8.encode('demo/T')),
      eClass(1),
      eUtf8(utf8.encode('java/lang/Object')),
      eClass(3),
    ];

List<int> rawClass({
  required List<List<int>> pool,
  required int thisClass,
  required int superClass,
  int? poolCountOverride,
  int major = 61,
  int minor = 0,
  int accessFlags = 0x0021,
  List<int> interfaces = const [],
  int fieldCount = 0,
  List<int> fields = const [],
  int methodCount = 0,
  List<int> methods = const [],
  int classAttrCount = 0,
  List<int> classAttrs = const [],
}) =>
    [
      ...u4(0xCAFEBABE),
      ...u2(minor),
      ...u2(major),
      // Wide (Long/Double) entries occupy two slots, so callers
      // with wide pools pass the count explicitly.
      ...u2(poolCountOverride ?? pool.length + 1),
      for (final e in pool) ...e,
      ...u2(accessFlags),
      ...u2(thisClass),
      ...u2(superClass),
      ...u2(interfaces.length ~/ 2),
      ...interfaces,
      ...u2(fieldCount),
      ...fields,
      ...u2(methodCount),
      ...methods,
      ...u2(classAttrCount),
      ...classAttrs,
    ];

List<int> attrChunk(int nameIdx, List<int> info) =>
    [...u2(nameIdx), ...u4(info.length), ...info];

List<int> codeBody({
  required int maxStack,
  required int maxLocals,
  required List<int> code,
  List<int> exceptions = const [],
  int nestedCount = 0,
  List<int> nested = const [],
}) =>
    [
      ...u2(maxStack),
      ...u2(maxLocals),
      ...u4(code.length),
      ...code,
      ...u2(exceptions.length ~/ 8),
      ...exceptions,
      ...u2(nestedCount),
      ...nested,
    ];

List<int> methodChunk({
  required int flags,
  required int name,
  required int desc,
  int attrCount = 0,
  List<int> attrs = const [],
}) =>
    [...u2(flags), ...u2(name), ...u2(desc), ...u2(attrCount), ...attrs];

List<int> fieldChunk({
  required int flags,
  required int name,
  required int desc,
  int attrCount = 0,
  List<int> attrs = const [],
}) =>
    [...u2(flags), ...u2(name), ...u2(desc), ...u2(attrCount), ...attrs];

/// Transcription of the source's `synthetic_class_with_member_refs`
/// helper (same pool order, same dedup keys).
List<int> syntheticClassWithMemberRefs() {
  final entries = <List<int>>[];
  final keys = <String, int>{};
  int add(String key, List<int> payload) {
    final hit = keys[key];
    if (hit != null) return hit;
    entries.add(payload);
    keys[key] = entries.length;
    return entries.length;
  }

  int utf8e(String v) {
    final enc = utf8.encode(v);
    return add('Utf8:$v', [1, ...u2(enc.length), ...enc]);
  }

  int classRef(String v) {
    final n = utf8e(v);
    return add('Class:$v', [7, ...u2(n)]);
  }

  final thisClass = classRef('demo/Refs');
  final superClass = classRef('java/lang/Object');
  final methodName = utf8e('main');
  final methodDesc = utf8e('()V');
  final codeName = utf8e('Code');
  utf8e('VALUE');
  utf8e('I');
  final fieldNat =
      add('Nat:VALUE:I', [12, ...u2(utf8e('VALUE')), ...u2(utf8e('I'))]);
  add('Field:demo/Refs:VALUE:I', [9, ...u2(thisClass), ...u2(fieldNat)]);
  final methodNat =
      add('Nat:helper:()I', [12, ...u2(utf8e('helper')), ...u2(utf8e('()I'))]);
  add('Method:demo/Refs:helper:()I', [10, ...u2(thisClass), ...u2(methodNat)]);

  final body = codeBody(maxStack: 0, maxLocals: 1, code: [0xB1]);
  final attr = attrChunk(codeName, body);
  final method = methodChunk(
      flags: 0x0009,
      name: methodName,
      desc: methodDesc,
      attrCount: 1,
      attrs: attr);
  return rawClass(
      pool: entries,
      thisClass: thisClass,
      superClass: superClass,
      methodCount: 1,
      methods: method);
}

/// Transcription of the source's `class_with_nested_code_attribute`
/// helper.
List<int> nestedCodeClass() {
  final entries = <List<int>>[];
  final keys = <String, int>{};
  int add(String key, List<int> payload) {
    final hit = keys[key];
    if (hit != null) return hit;
    entries.add(payload);
    keys[key] = entries.length;
    return entries.length;
  }

  int utf8e(String v) {
    final enc = utf8.encode(v);
    return add('Utf8:$v', [1, ...u2(enc.length), ...enc]);
  }

  int classRef(String v) {
    final n = utf8e(v);
    return add('Class:$v', [7, ...u2(n)]);
  }

  final thisClass = classRef('demo/Nested');
  final superClass = classRef('java/lang/Object');
  final methodName = utf8e('main');
  final methodDesc = utf8e('()V');
  final codeName = utf8e('Code');

  final nestedBody = codeBody(maxStack: 0, maxLocals: 0, code: [0xB1]);
  final outerBody = codeBody(
      maxStack: 0,
      maxLocals: 1,
      code: [0xB1],
      nestedCount: 1,
      nested: attrChunk(codeName, nestedBody));
  final attr = attrChunk(codeName, outerBody);
  final method = methodChunk(
      flags: 0x0009,
      name: methodName,
      desc: methodDesc,
      attrCount: 1,
      attrs: attr);
  return rawClass(
      pool: entries,
      thisClass: thisClass,
      superClass: superClass,
      methodCount: 1,
      methods: method);
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ref/mutf8-nul', (_) {
      // The decoder is private here, so the mirror drives it
      // through pool Utf8 entries (slot 5 over the std prefix).
      String decode(List<int> payload) {
        final bytes = rawClass(
            pool: [...stdPrefix(), eUtf8(payload)],
            thisClass: 2,
            superClass: 4);
        return parseClassFile(bytes).getUtf8(5);
      }

      expect(decode([0xC0, 0x80, 0x41, 0xC3, 0xBF]) == '\u0000A\u00FF')
          .toBeTruthy();
      expect(decode(utf8.encode('plain')) == 'plain').toBeTruthy();
      expectFormatError(
          () => decode([0xC0]),
          'Invalid modified UTF-8 payload: invalid utf-8 sequence of '
          '1 bytes from index 0');
      expectFormatError(
          () => decode([0xC0, 0x80, 0xFF]),
          'Invalid modified UTF-8 payload: invalid utf-8 sequence of '
          '1 bytes from index 1');
      return const Pass();
    })
    ..add('ref/builds-and-parses', (_) {
      final bytes = buildMinimalClassFile(const BuildMinimalClassFileParams(
        className: 'demo/Example',
        methodName: 'main',
        descriptor: '([Ljava/lang/String;)V',
        code: [0xB1],
        maxStack: 0,
        maxLocals: 1,
        constants: [IntegerConstant(7), StringConstant('hello')],
      ));
      final parsed = parseClassFile(bytes);
      expect(parsed.thisClassName == 'demo/Example').toBeTruthy();
      expect(parsed.superClassName == 'java/lang/Object').toBeTruthy();
      expect(parsed.version.major == 61).toBeTruthy();
      final method = parsed.findMethod('main', '([Ljava/lang/String;)V')!;
      expect(listsEqual(method.codeAttribute()!.code, [0xB1])).toBeTruthy();
      final constants = <ResolvedConstant>[];
      for (var i = 0; i < parsed.constantPool.length; i++) {
        final entry = parsed.constantPool[i];
        if (entry is CpInteger || entry is CpString || entry is CpUtf8) {
          constants.add(parsed.resolveConstant(i));
        }
      }
      expect(constants.contains(const ResolvedInteger(7))).toBeTruthy();
      expect(constants.contains(const ResolvedString('hello'))).toBeTruthy();
      return const Pass();
    })
    ..add('ref/rejects-invalid-magic', (_) {
      try {
        parseClassFile([0, 1, 2, 3]);
      } on ClassFileFormatError catch (e) {
        expect(e.toString().contains('Invalid class-file magic')).toBeTruthy();
        // Strengthened to the exact text (the source only checks
        // the substring).
        expect(e.toString() ==
                'Invalid class-file magic: expected 0xCAFEBABE, '
                    'got 0x00010203')
            .toBeTruthy();
        return const Pass();
      }
      throw StateError('expected a format error, parsed cleanly');
    })
    ..add('ref/resolves-member-refs', (_) {
      final parsed = parseClassFile(syntheticClassWithMemberRefs());
      var fieldrefIndex = -1;
      var methodrefIndex = -1;
      for (var i = 0; i < parsed.constantPool.length; i++) {
        final entry = parsed.constantPool[i];
        if (fieldrefIndex < 0 && entry is CpFieldref) {
          fieldrefIndex = i;
        }
        if (methodrefIndex < 0 && entry is CpMethodref) {
          methodrefIndex = i;
        }
      }
      expect(parsed.resolveFieldref(fieldrefIndex) ==
              const JvmFieldReference(
                  className: 'demo/Refs', name: 'VALUE', descriptor: 'I'))
          .toBeTruthy();
      expect(parsed.resolveMethodref(methodrefIndex) ==
              const JvmMethodReference(
                  className: 'demo/Refs', name: 'helper', descriptor: '()I'))
          .toBeTruthy();
      return const Pass();
    })
    ..add('ref/nested-code-stays-raw', (_) {
      // Source name: `rejects_nested_code_attribute_recursion` —
      // but the assertions prove the nested "Code" attribute parses
      // as RAW (the rejection arm is dead). Mirrored honestly.
      final parsed = parseClassFile(nestedCodeClass());
      final code = parsed.findMethod('main', '()V')!.codeAttribute()!;
      expect(code.nestedAttributes.length == 1).toBeTruthy();
      expect(code.nestedAttributes[0].name == 'Code').toBeTruthy();
      return const Pass();
    })
    ..add('edge/build-gates', (_) {
      BuildMinimalClassFileParams p({
        String className = 'C',
        String methodName = 'm',
        String descriptor = '()V',
      }) =>
          BuildMinimalClassFileParams(
              className: className,
              methodName: methodName,
              descriptor: descriptor);

      // Empty-name guards (source order: class, method, descriptor).
      expectFormatError(() => buildMinimalClassFile(p(className: '')),
          'class name must not be empty');
      expectFormatError(() => buildMinimalClassFile(p(methodName: '')),
          'method name must not be empty');
      expectFormatError(() => buildMinimalClassFile(p(descriptor: '')),
          'descriptor must not be empty');

      // Empty super-class defaults to java/lang/Object.
      final defaulted = parseClassFile(buildMinimalClassFile(
          const BuildMinimalClassFileParams(
              className: 'C',
              methodName: 'm',
              descriptor: '()V',
              superClassName: '')));
      expect(defaulted.superClassName == 'java/lang/Object').toBeTruthy();
      final explicit = parseClassFile(buildMinimalClassFile(
          const BuildMinimalClassFileParams(
              className: 'C',
              methodName: 'm',
              descriptor: '()V',
              superClassName: 'a/B')));
      expect(explicit.superClassName == 'a/B').toBeTruthy();

      // Versions, flags, stack, locals round-trip at the edges.
      for (final v in [0, 1, 61, 65535]) {
        final f = parseClassFile(buildMinimalClassFile(
            BuildMinimalClassFileParams(
                className: 'C',
                methodName: 'm',
                descriptor: '()V',
                majorVersion: v,
                minorVersion: 65535 - v,
                maxStack: v,
                maxLocals: 65535 - v,
                classAccessFlags: v,
                methodAccessFlags: 65535 - v)));
        expect(f.version.major == v).toBeTruthy();
        expect(f.version.minor == 65535 - v).toBeTruthy();
        expect(f.accessFlags == v).toBeTruthy();
        final m = f.methods[0];
        expect(m.accessFlags == 65535 - v).toBeTruthy();
        expect(m.codeAttribute()!.maxStack == v).toBeTruthy();
        expect(m.codeAttribute()!.maxLocals == 65535 - v).toBeTruthy();
      }

      // Integer extremes and unicode strings round-trip.
      final extremes = parseClassFile(buildMinimalClassFile(
          const BuildMinimalClassFileParams(
              className: 'C',
              methodName: 'm',
              descriptor: '()V',
              constants: [
            IntegerConstant(-2147483648),
            IntegerConstant(2147483647),
            StringConstant('héllo→world✓'),
          ])));
      final resolved = <ResolvedConstant>[];
      for (var i = 0; i < extremes.constantPool.length; i++) {
        final e = extremes.constantPool[i];
        if (e is CpInteger || e is CpString) {
          resolved.add(extremes.resolveConstant(i));
        }
      }
      expect(resolved.contains(const ResolvedInteger(-2147483648)))
          .toBeTruthy();
      expect(resolved.contains(const ResolvedInteger(2147483647))).toBeTruthy();
      expect(resolved.contains(const ResolvedString('héllo→world✓')))
          .toBeTruthy();

      // Empty code is fine.
      final empty = parseClassFile(buildMinimalClassFile(p()));
      expect(empty.methods[0].codeAttribute()!.code.isEmpty).toBeTruthy();

      // Dedup: repeated constants share one pool entry each.
      final dedup = parseClassFile(buildMinimalClassFile(
          const BuildMinimalClassFileParams(
              className: 'Code',
              methodName: 'Code',
              descriptor: '()V',
              constants: [
            IntegerConstant(7),
            IntegerConstant(7),
            StringConstant('x'),
            StringConstant('x'),
          ])));
      var sevens = 0;
      var codes = 0;
      for (final e in dedup.constantPool) {
        if (e == const CpInteger(7)) sevens++;
        if (e == const CpUtf8('Code')) codes++;
      }
      expect(sevens == 1).toBeTruthy();
      expect(codes == 1).toBeTruthy();
      return const Pass();
    })
    ..add('edge/pool-resolution', (_) {
      final parsed = parseClassFile(rawClass(
          pool: [...stdPrefix(), eInt(42)], thisClass: 2, superClass: 4));

      // Wrong-type lookups, exact messages.
      expectFormatError(() => parsed.getUtf8(2),
          'Constant pool entry 2 is not a UTF-8 string');
      expectFormatError(() => parsed.resolveClassName(1),
          'Constant pool entry 1 is not a Class entry');
      expectFormatError(() => parsed.resolveNameAndType(1),
          'Constant pool entry 1 is not a NameAndType entry');
      expectFormatError(() => parsed.resolveFieldref(1),
          'Constant pool entry 1 is not a Fieldref entry');
      expectFormatError(() => parsed.resolveMethodref(1),
          'Constant pool entry 1 is not a Methodref entry');

      // The Debug-bearing message for a non-loadable constant.
      expectFormatError(
          () => parsed.resolveConstant(2),
          'Constant pool entry 2 is not a loadable constant: '
          'Class { name_index: 1 }');
      expect(parsed.resolveConstant(5) == const ResolvedInteger(42))
          .toBeTruthy();

      // Index bounds: 0, negative, and past-the-end.
      for (final bad in [0, -1, 99]) {
        expectFormatError(() => parsed.getUtf8(bad),
            'Constant pool index $bad is out of range');
      }

      // Reserved wide slot: distinct message via entry()...
      final wide = parseClassFile(rawClass(
          pool: [...stdPrefix(), eLong(9)],
          poolCountOverride: 7,
          thisClass: 2,
          superClass: 4));
      expect(wide.constantPool[6] == null).toBeTruthy();
      expectFormatError(() => wide.resolveConstant(6),
          'Constant pool index 6 points at a reserved wide slot');

      // ...but flattened to "out of range" on the parse path
      // (source quirk: the free get_utf8 flattens both).
      final flatPool = [
        ...stdPrefix(),
        eLong(9),
        eUtf8([0x41])
      ];
      final flat = rawClass(
          pool: flatPool,
          poolCountOverride: 8,
          thisClass: 2,
          superClass: 4,
          methodCount: 1,
          methods: methodChunk(flags: 0, name: 6, desc: 7));
      expectFormatError(
          () => parseClassFile(flat), 'Constant pool entry 6 is out of range');

      // Resolution precedence: name-and-type before class.
      final precPool = [
        ...stdPrefix(),
        eFieldref(99, 1), // index 5: bad class AND bad nat
        eUtf8(utf8.encode('N')), // 6
        eUtf8(utf8.encode('()V')), // 7
        eNat(6, 7), // 8
        eFieldref(99, 8), // 9: good nat, bad class
      ];
      final prec =
          parseClassFile(rawClass(pool: precPool, thisClass: 2, superClass: 4));
      expectFormatError(() => prec.resolveFieldref(5),
          'Constant pool entry 1 is not a NameAndType entry');
      expectFormatError(() => prec.resolveFieldref(9),
          'Constant pool index 99 is out of range');

      // This-class resolves before super-class.
      final order = rawClass(pool: stdPrefix(), thisClass: 99, superClass: 98);
      expectFormatError(() => parseClassFile(order),
          'Constant pool index 99 is out of range');
      return const Pass();
    })
    ..add('edge/parse-gates', (_) {
      List<int> stdBytes() =>
          rawClass(pool: stdPrefix(), thisClass: 2, superClass: 4);

      // Truncation contexts (need/have).
      expectFormatError(() => parseClassFile([]),
          'Unexpected end of class file: need 4 bytes, have 0');
      expectFormatError(() => parseClassFile([0xCA]),
          'Unexpected end of class file: need 4 bytes, have 1');

      // Trailing top-level bytes.
      expectFormatError(() => parseClassFile([...stdBytes(), 0]),
          'Trailing bytes after class-file parse: 1');

      // Unsupported tag aborts before consuming the entry.
      expectFormatError(
          () => parseClassFile(rawClass(pool: [
                ...stdPrefix(),
                [2, 0, 0]
              ], thisClass: 2, superClass: 4)),
          'Unsupported constant-pool tag: 2');

      // Odd versions pass through unvalidated.
      final old = parseClassFile(rawClass(
          pool: stdPrefix(), thisClass: 2, superClass: 4, major: 45, minor: 3));
      expect(old.version == const JvmClassVersion(major: 45, minor: 3))
          .toBeTruthy();

      // Interfaces are skipped, never modelled.
      final ifaces = parseClassFile(rawClass(
          pool: stdPrefix(),
          thisClass: 2,
          superClass: 4,
          interfaces: [0, 5, 0, 9]));
      expect(ifaces.thisClassName == 'demo/T').toBeTruthy();

      // Fields parse (name/descriptor/flags); their attributes —
      // even a Code-named one — are skipped.
      final withFields = parseClassFile(rawClass(
          pool: [
            ...stdPrefix(),
            eUtf8(utf8.encode('VALUE')), // 5
            eUtf8(utf8.encode('J')), // 6
            eUtf8(utf8.encode('Code')), // 7
          ],
          thisClass: 2,
          superClass: 4,
          fieldCount: 1,
          fields: fieldChunk(
              flags: 0x0009,
              name: 5,
              desc: 6,
              attrCount: 1,
              attrs: attrChunk(7, [1, 2, 3]))));
      expect(withFields.fields.length == 1).toBeTruthy();
      expect(withFields.fields[0] ==
              const JvmFieldInfo(
                  accessFlags: 0x0009, name: 'VALUE', descriptor: 'J'))
          .toBeTruthy();

      // Methods: multiples, find variants, raw passthrough.
      final pool = [
        ...stdPrefix(),
        eUtf8(utf8.encode('a')), // 5
        eUtf8(utf8.encode('b')), // 6
        eUtf8(utf8.encode('()V')), // 7
        eUtf8(utf8.encode('StackMap')), // 8
      ];
      final two = parseClassFile(rawClass(
          pool: pool,
          thisClass: 2,
          superClass: 4,
          methodCount: 2,
          methods: [
            ...methodChunk(
                flags: 1,
                name: 5,
                desc: 7,
                attrCount: 1,
                attrs: attrChunk(8, [9, 9])),
            ...methodChunk(flags: 2, name: 6, desc: 7),
          ]));
      expect(two.methods.length == 2).toBeTruthy();
      expect(two.findMethod('a') == two.methods[0]).toBeTruthy();
      expect(two.findMethod('a', '()V') == two.methods[0]).toBeTruthy();
      expect(two.findMethod('a', '(I)V') == null).toBeTruthy();
      expect(two.findMethod('zzz') == null).toBeTruthy();
      expect(two.methods[0].codeAttribute() == null).toBeTruthy();
      expect(two.methods[0].attributes[0] ==
              const MethodRaw(JvmAttributeInfo(name: 'StackMap', info: [9, 9])))
          .toBeTruthy();

      // Exception tables are skipped; nested raw attrs kept.
      final excPool = [
        ...stdPrefix(),
        eUtf8(utf8.encode('m')), // 5
        eUtf8(utf8.encode('()V')), // 6
        eUtf8(utf8.encode('Code')), // 7
        eUtf8(utf8.encode('LineNumberTable')), // 8
      ];
      final exc = parseClassFile(rawClass(
          pool: excPool,
          thisClass: 2,
          superClass: 4,
          methodCount: 1,
          methods: methodChunk(
              flags: 0,
              name: 5,
              desc: 6,
              attrCount: 1,
              attrs: attrChunk(
                  7,
                  codeBody(
                      maxStack: 2,
                      maxLocals: 3,
                      code: [0xB1],
                      exceptions: [0, 1, 2, 3, 4, 5, 6, 7],
                      nestedCount: 1,
                      nested: attrChunk(8, [4, 5]))))));
      final excCode = exc.methods[0].codeAttribute()!;
      expect(listsEqual(excCode.code, [0xB1])).toBeTruthy();
      expect(excCode.nestedAttributes.length == 1).toBeTruthy();
      expect(excCode.nestedAttributes[0] ==
              const JvmAttributeInfo(name: 'LineNumberTable', info: [4, 5]))
          .toBeTruthy();

      // Trailing bytes inside a Code attribute.
      final trailingBody = codeBody(maxStack: 0, maxLocals: 1, code: [0xB1]);
      final trailing = rawClass(
          pool: excPool,
          thisClass: 2,
          superClass: 4,
          methodCount: 1,
          methods: methodChunk(
              flags: 0,
              name: 5,
              desc: 6,
              attrCount: 1,
              attrs: attrChunk(7, [...trailingBody, 0xFF])));
      expectFormatError(() => parseClassFile(trailing),
          'trailing bytes inside Code attribute');

      // Truncated Code body.
      final trunc = rawClass(
          pool: excPool,
          thisClass: 2,
          superClass: 4,
          methodCount: 1,
          methods: methodChunk(
              flags: 0,
              name: 5,
              desc: 6,
              attrCount: 1,
              attrs: attrChunk(7, [0, 1])));
      expectFormatError(() => parseClassFile(trunc),
          'Unexpected end of class file: need 2 bytes, have 0');
      return const Pass();
    })
    ..add('edge/wide-slots', (_) {
      // Long extremes round-trip exactly (i64 is exact in int).
      for (final v in [
        0,
        1,
        -1,
        9,
        -9,
        0x7FFFFFFFFFFFFFFF,
        -0x8000000000000000
      ]) {
        final f = parseClassFile(rawClass(
            pool: [...stdPrefix(), eLong(v)],
            poolCountOverride: 7,
            thisClass: 2,
            superClass: 4));
        expect(f.constantPool[5] == CpLong(v)).toBeTruthy();
        expect(f.constantPool[6] == null).toBeTruthy();
        expect(f.resolveConstant(5) == ResolvedLong(v)).toBeTruthy();
      }

      // Doubles round-trip by bits.
      for (final v in [0.5, -3.25, 1e300, 5e-324, 1.7976931348623157e308]) {
        final f = parseClassFile(rawClass(
            pool: [...stdPrefix(), eDouble(v)],
            poolCountOverride: 7,
            thisClass: 2,
            superClass: 4));
        expect((f.constantPool[5] as CpDouble).value == v).toBeTruthy();
        expect(f.resolveConstant(5) == ResolvedDouble(v)).toBeTruthy();
      }

      // NaN is unequal to itself (Rust PartialEq parity).
      final nan = parseClassFile(rawClass(
          pool: [...stdPrefix(), eDouble(double.nan)],
          poolCountOverride: 7,
          thisClass: 2,
          superClass: 4));
      final nanValue = (nan.constantPool[5] as CpDouble).value;
      expect(nanValue.isNaN).toBeTruthy();
      expect(nan.constantPool[5] == nan.constantPool[5]).toEqual(false);

      // The pool list spans the reserved slots.
      expect(nan.constantPool.length == 7).toBeTruthy();
      return const Pass();
    })
    ..add('edge/mutf8-table', (_) {
      String decode(List<int> payload) {
        final bytes = rawClass(
            pool: [...stdPrefix(), eUtf8(payload)],
            thisClass: 2,
            superClass: 4);
        return parseClassFile(bytes).getUtf8(5);
      }

      void expectOk(List<int> payload, String want) {
        expect(decode(payload) == want).toBeTruthy();
      }

      void expectBad(List<int> payload, String inner) {
        expectFormatError(
            () => decode(payload), 'Invalid modified UTF-8 payload: $inner');
      }

      expectOk([], '');
      expectOk([0x41], 'A');
      expectOk([0xC3, 0xBF], 'ÿ');
      expectOk([0xE2, 0x82, 0xAC], '€');
      expectOk([0xF0, 0x90, 0x8C, 0xBC], '\u{1033C}');
      expectOk([0xC0, 0x80], '\u0000');
      expectBad([0x80], 'invalid utf-8 sequence of 1 bytes from index 0');
      expectBad([0xC3, 0x28], 'invalid utf-8 sequence of 1 bytes from index 0');
      expectBad([0xC2], 'incomplete utf-8 byte sequence from index 0');
      expectBad([0xE2], 'incomplete utf-8 byte sequence from index 0');
      expectBad([0xE2, 0x82], 'incomplete utf-8 byte sequence from index 0');
      expectBad([0xF0], 'incomplete utf-8 byte sequence from index 0');
      expectBad([0xF0, 0x90], 'incomplete utf-8 byte sequence from index 0');
      expectBad(
          [0xF0, 0x90, 0x28], 'invalid utf-8 sequence of 2 bytes from index 0');
      expectBad(
          [0xE2, 0x82, 0x28], 'invalid utf-8 sequence of 2 bytes from index 0');
      expectBad(
          [0xF0, 0x90, 0x80], 'incomplete utf-8 byte sequence from index 0');
      expectBad([0xF0, 0x90, 0x80, 0x28],
          'invalid utf-8 sequence of 3 bytes from index 0');
      expectBad([0xC0, 0xAF], 'invalid utf-8 sequence of 1 bytes from index 0');
      expectBad(
          [0xED, 0xA0, 0x80], 'invalid utf-8 sequence of 1 bytes from index 0');
      expectBad([0xF4, 0x90, 0x80, 0x80],
          'invalid utf-8 sequence of 1 bytes from index 0');
      expectBad([0xC0], 'invalid utf-8 sequence of 1 bytes from index 0');
      // Slow path: [C0, C0, 80] maps to [C0, 00], failing at 0.
      expectBad(
          [0xC0, 0xC0, 0x80], 'invalid utf-8 sequence of 1 bytes from index 0');
      expectBad([0x61, 0xC0], 'invalid utf-8 sequence of 1 bytes from index 1');
      return const Pass();
    })
    ..add('edge/range-errors', (_) {
      BuildMinimalClassFileParams p({
        List<int> code = const [0xB1],
        int maxStack = 0,
        int maxLocals = 0,
        List<MinimalClassConstant> constants = const [],
        int majorVersion = 61,
        int minorVersion = 0,
        int classAccessFlags = 0x0021,
        int methodAccessFlags = 0x0009,
      }) =>
          BuildMinimalClassFileParams(
              className: 'C',
              methodName: 'm',
              descriptor: '()V',
              code: code,
              maxStack: maxStack,
              maxLocals: maxLocals,
              constants: constants,
              majorVersion: majorVersion,
              minorVersion: minorVersion,
              classAccessFlags: classAccessFlags,
              methodAccessFlags: methodAccessFlags);

      expectRangeError(() => buildMinimalClassFile(p(code: [-1])));
      expectRangeError(() => buildMinimalClassFile(p(code: [256])));
      for (final bad in [-1, 65536]) {
        expectRangeError(() => buildMinimalClassFile(p(maxStack: bad)));
        expectRangeError(() => buildMinimalClassFile(p(maxLocals: bad)));
        expectRangeError(() => buildMinimalClassFile(p(majorVersion: bad)));
        expectRangeError(() => buildMinimalClassFile(p(minorVersion: bad)));
        expectRangeError(() => buildMinimalClassFile(p(classAccessFlags: bad)));
        expectRangeError(
            () => buildMinimalClassFile(p(methodAccessFlags: bad)));
      }
      expectRangeError(() => buildMinimalClassFile(
          p(constants: [const IntegerConstant(2147483648)])));
      expectRangeError(() => buildMinimalClassFile(
          p(constants: [const IntegerConstant(-2147483649)])));

      // Parse-side input bytes.
      expectRangeError(() => parseClassFile([-1]));
      expectRangeError(() => parseClassFile([256]));

      // Representability beats domain: bad int + empty name still
      // raises RangeError (checked first).
      expectRangeError(() => buildMinimalClassFile(
          const BuildMinimalClassFileParams(
              className: '', methodName: '', descriptor: '()V', maxStack: -1)));
      return const Pass();
    })
    ..add('edge/value-semantics', (_) {
      void check<T>(T a, T b, T c) {
        expect(a == b).toBeTruthy();
        expect(a.hashCode == b.hashCode).toBeTruthy();
        expect(a == c).toEqual(false);
        expect(a == Object()).toEqual(false);
        expect(a.toString().isNotEmpty).toBeTruthy();
      }

      // Every public constant, exact values.
      expect(accPublic == 0x0001).toBeTruthy();
      expect(accStatic == 0x0008).toBeTruthy();
      expect(accSuper == 0x0020).toBeTruthy();
      expect(aconstNull == 0x01).toBeTruthy();
      expect(aload == 0x19).toBeTruthy();
      expect(astore == 0x3A).toBeTruthy();
      expect(dup == 0x59).toBeTruthy();
      expect(aaload == 0x32).toBeTruthy();
      expect(aastore == 0x53).toBeTruthy();
      expect(anewarray == 0xBD).toBeTruthy();
      expect(ifnull == 0xC6).toBeTruthy();
      expect(ifnonnull == 0xC7).toBeTruthy();
      expect(gotoOpcode == 0xA7).toBeTruthy();
      expect(swap == 0x5F).toBeTruthy();

      // Params defaults mirror the source Default impl.
      const d = BuildMinimalClassFileParams();
      expect(d.majorVersion == 61).toBeTruthy();
      expect(d.minorVersion == 0).toBeTruthy();
      expect(d.classAccessFlags == 0x0021).toBeTruthy();
      expect(d.methodAccessFlags == 0x0009).toBeTruthy();
      expect(d.superClassName == 'java/lang/Object').toBeTruthy();
      expect(d.className.isEmpty).toBeTruthy();

      check(
          const JvmClassVersion(major: 61, minor: 0),
          const JvmClassVersion(major: 61, minor: 0),
          const JvmClassVersion(major: 52, minor: 0));
      check(const CpUtf8('a'), const CpUtf8('a'), const CpUtf8('b'));
      check(const CpInteger(1), const CpInteger(1), const CpInteger(2));
      check(const CpLong(1), const CpLong(1), const CpLong(2));
      check(const CpDouble(0.5), const CpDouble(0.5), const CpDouble(1.5));
      check(const CpClass(nameIndex: 1), const CpClass(nameIndex: 1),
          const CpClass(nameIndex: 2));
      check(const CpString(stringIndex: 1), const CpString(stringIndex: 1),
          const CpString(stringIndex: 2));
      check(
          const CpNameAndType(nameIndex: 1, descriptorIndex: 2),
          const CpNameAndType(nameIndex: 1, descriptorIndex: 2),
          const CpNameAndType(nameIndex: 1, descriptorIndex: 3));
      check(
          const CpFieldref(classIndex: 1, nameAndTypeIndex: 2),
          const CpFieldref(classIndex: 1, nameAndTypeIndex: 2),
          const CpFieldref(classIndex: 1, nameAndTypeIndex: 3));
      check(
          const CpMethodref(classIndex: 1, nameAndTypeIndex: 2),
          const CpMethodref(classIndex: 1, nameAndTypeIndex: 2),
          const CpMethodref(classIndex: 2, nameAndTypeIndex: 2));
      check(
          const JvmFieldReference(className: 'c', name: 'n', descriptor: 'd'),
          const JvmFieldReference(className: 'c', name: 'n', descriptor: 'd'),
          const JvmFieldReference(className: 'c', name: 'x', descriptor: 'd'));
      check(
          const JvmMethodReference(className: 'c', name: 'n', descriptor: 'd'),
          const JvmMethodReference(className: 'c', name: 'n', descriptor: 'd'),
          const JvmMethodReference(className: 'c', name: 'n', descriptor: 'x'));
      check(
          const JvmAttributeInfo(name: 'a', info: [1]),
          const JvmAttributeInfo(name: 'a', info: [1]),
          const JvmAttributeInfo(name: 'a', info: [2]));
      JvmCodeAttribute codeOf(int stack) => JvmCodeAttribute(
          name: 'Code',
          maxStack: stack,
          maxLocals: 1,
          code: [0xB1],
          nestedAttributes: []);
      check(codeOf(1), codeOf(1), codeOf(2));
      check(
          const MethodCode(JvmCodeAttribute(
              name: 'Code',
              maxStack: 1,
              maxLocals: 1,
              code: [1],
              nestedAttributes: [])),
          const MethodCode(JvmCodeAttribute(
              name: 'Code',
              maxStack: 1,
              maxLocals: 1,
              code: [1],
              nestedAttributes: [])),
          const MethodRaw(JvmAttributeInfo(name: 'Code', info: [1])));
      check(
          const MethodRaw(JvmAttributeInfo(name: 'a', info: [1])),
          const MethodRaw(JvmAttributeInfo(name: 'a', info: [1])),
          const MethodRaw(JvmAttributeInfo(name: 'b', info: [1])));
      JvmMethodInfo methodOf(String name) => JvmMethodInfo(
          accessFlags: 9, name: name, descriptor: '()V', attributes: []);
      check(methodOf('a'), methodOf('a'), methodOf('b'));
      check(
          const JvmFieldInfo(accessFlags: 9, name: 'f', descriptor: 'J'),
          const JvmFieldInfo(accessFlags: 9, name: 'f', descriptor: 'J'),
          const JvmFieldInfo(accessFlags: 8, name: 'f', descriptor: 'J'));
      check(const ResolvedUtf8('a'), const ResolvedUtf8('a'),
          const ResolvedUtf8('b'));
      check(const ResolvedInteger(1), const ResolvedInteger(1),
          const ResolvedInteger(2));
      check(
          const ResolvedLong(1), const ResolvedLong(1), const ResolvedLong(2));
      check(const ResolvedDouble(0.5), const ResolvedDouble(0.5),
          const ResolvedDouble(1.5));
      check(const ResolvedString('a'), const ResolvedString('a'),
          const ResolvedString('b'));
      check(
          const BuildMinimalClassFileParams(
              className: 'C', methodName: 'm', descriptor: '()V'),
          const BuildMinimalClassFileParams(
              className: 'C', methodName: 'm', descriptor: '()V'),
          const BuildMinimalClassFileParams(
              className: 'D', methodName: 'm', descriptor: '()V'));
      check(const IntegerConstant(1), const IntegerConstant(1),
          const IntegerConstant(2));
      check(const StringConstant('a'), const StringConstant('a'),
          const StringConstant('b'));
      check(const ClassFileFormatError('x'), const ClassFileFormatError('x'),
          const ClassFileFormatError('y'));

      // Whole-file equality.
      final f1 = parseClassFile(syntheticClassWithMemberRefs());
      final f2 = parseClassFile(syntheticClassWithMemberRefs());
      final f3 = parseClassFile(nestedCodeClass());
      check(f1, f2, f3);
      return const Pass();
    })
    ..add('edge/debug-messages', (_) {
      // resolveConstant Debug renderings for every non-loadable
      // shape (Class is pinned in edge/pool-resolution).
      final nat = parseClassFile(rawClass(
          pool: [...stdPrefix(), eNat(1, 3)], thisClass: 2, superClass: 4));
      expectFormatError(
          () => nat.resolveConstant(5),
          'Constant pool entry 5 is not a loadable constant: '
          'NameAndType { name_index: 1, descriptor_index: 3 }');
      final refs = parseClassFile(rawClass(pool: [
        ...stdPrefix(),
        eNat(1, 3), // 5
        eFieldref(2, 5), // 6
        eMethodref(2, 5), // 7
      ], thisClass: 2, superClass: 4));
      expectFormatError(
          () => refs.resolveConstant(6),
          'Constant pool entry 6 is not a loadable constant: '
          'Fieldref { class_index: 2, name_and_type_index: 5 }');
      expectFormatError(
          () => refs.resolveConstant(7),
          'Constant pool entry 7 is not a loadable constant: '
          'Methodref { class_index: 2, name_and_type_index: 5 }');

      // Parse-path name lookup against a non-Utf8 entry.
      final badName = rawClass(
          pool: stdPrefix(),
          thisClass: 2,
          superClass: 4,
          methodCount: 1,
          methods: methodChunk(flags: 0, name: 2, desc: 1));
      expectFormatError(() => parseClassFile(badName),
          'Constant pool entry 2 is not a UTF-8 string');

      // The overlong-string error embeds the Rust-Debug-escaped
      // value: every escape class pinned (tab, LF, CR, quote,
      // backslash, C0 control, DEL, C1 control, passthrough).
      const prefix = '\t\n\r"\\\u0001\u007F\u0080é';
      final prefixBytes = utf8.encode(prefix).length;
      final over = prefix + 'A' * (65536 - prefixBytes);
      expect(utf8.encode(over).length == 65536).toBeTruthy();
      expectFormatError(
          () => buildMinimalClassFile(BuildMinimalClassFileParams(
              className: over, methodName: 'm', descriptor: '()V')),
          'UTF-8 constant "\\t\\n\\r\\"\\\\\\u{1}\\u{7f}\\u{80}é'
          '${'A' * (65536 - prefixBytes)}" exceeds 65535 bytes');
      // The boundary itself (exactly 65535 bytes) builds fine.
      final exact = prefix + 'A' * (65535 - prefixBytes);
      final ok = parseClassFile(buildMinimalClassFile(
          BuildMinimalClassFileParams(
              className: exact, methodName: 'm', descriptor: '()V')));
      expect(ok.thisClassName == exact).toBeTruthy();
      return const Pass();
    })
    ..add('edge/huge-pool-guards', (_) {
      // Base pool without constants is 7 entries (this 2 + super
      // 2 + method 1 + desc 1 + Code 1), so 65528 more trips the
      // build-level count guard, and one beyond trips add-level.
      BuildMinimalClassFileParams many(int n) => BuildMinimalClassFileParams(
              className: 'C',
              methodName: 'm',
              descriptor: '()V',
              constants: [
                for (var i = 0; i < n; i++) IntegerConstant(i),
              ]);
      expectFormatError(() => buildMinimalClassFile(many(65528)),
          'constant pool exceeds u16 count');
      expectFormatError(() => buildMinimalClassFile(many(65529)),
          'constant pool exceeds u16 count');
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
