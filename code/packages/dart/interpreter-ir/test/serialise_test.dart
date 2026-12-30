/// Mirrors of the reference `serialise` tests (27 tests).
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

bool _bytesEqual(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

IIRModule _makeModule() {
  final fn = IIRFunction(
    name: 'add',
    params: [('a', 'u8'), ('b', 'u8')],
    returnType: 'u8',
    instructions: [
      IIRInstr(
        op: 'add',
        dest: 'v0',
        srcs: [OpVar('a'), OpVar('b')],
        typeHint: 'u8',
      ),
      IIRInstr(op: 'ret', dest: null, srcs: [OpVar('v0')], typeHint: 'u8'),
    ],
  );
  final module = IIRModule(name: 'test.bas', language: 'basic');
  module.addOrReplace(fn);
  return module;
}

IIRModule _moduleWithRawBytes() {
  final m = _makeModule();
  m.addOrReplace(
    IIRFunction(
      name: 'bytes',
      params: [],
      returnType: 'str',
      instructions: [
        IIRInstr(
          op: 'str_const',
          dest: 's',
          srcs: [
            OpBytes([0x00, 0x0A, 0x80, 0xFF]),
          ],
          typeHint: 'str',
        ),
        IIRInstr(op: 'ret', dest: null, srcs: [OpVar('s')], typeHint: 'str'),
      ],
    ),
  );
  return m;
}

void main() {
  group('serialise', () {
    test('release is not on the wire', () {
      final m = _makeModule();
      final without = serialise(m);
      m.release = '5.38.0';
      final withRelease = serialise(m);
      expect(_bytesEqual(withRelease, without), isTrue);
      expect(deserialise(withRelease).release, isNull);
    });

    test('str max bytes round trips as version 1 2', () {
      for (final max in [0, 16, strMaxBytes, strMaxBytes + 1, 0xFFFFFFFF]) {
        final m = _makeModule();
        m.strMaxBytes = max;
        final bytes = serialise(m);
        expect(
          (bytes[4], bytes[5]),
          equals((1, 2)),
          reason: 'a ceiling is written as 1.2',
        );
        final tail = bytes.sublist(bytes.length - 5);
        expect(tail[0], equals(0x12));
        final tailVal =
            tail[1] | (tail[2] << 8) | (tail[3] << 16) | (tail[4] << 24);
        expect(tailVal, equals(max));
        final back = deserialise(bytes);
        expect(back.strMaxBytes, equals(max));
        expect(back.strCeiling(), equals(m.strCeiling()));
      }
    });

    test('no ceiling is written byte for byte as version 1 1', () {
      final m = _makeModule();
      final bytes = serialise(m);
      expect((bytes[4], bytes[5]), equals((1, 1)));
      expect(
        bytes.sublist(bytes.length - 10),
        equals([0x10, 0, 0, 0, 0, 0x11, 0, 0, 0, 0]),
      );
      expect(deserialise(bytes).strMaxBytes, isNull);
      final withCeiling = _makeModule();
      withCeiling.strMaxBytes = 16;
      final withBytes = serialise(withCeiling);
      expect(withBytes.length, equals(bytes.length + 5));
      expect(
        _bytesEqual(withBytes.sublist(6, bytes.length), bytes.sublist(6)),
        isTrue,
      );
    });

    test('a version 1 2 stream without its ceiling is an error', () {
      final m = _makeModule();
      m.strMaxBytes = 16;
      final bytes = serialise(m);
      final cut = bytes.sublist(0, bytes.length - 5);
      try {
        deserialise(cut);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(e.message.contains('unexpected end of data'), isTrue);
      }
      final wrongTag = List<int>.of(bytes);
      final at = wrongTag.length - 5;
      wrongTag[at] = 0x13;
      try {
        deserialise(wrongTag);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(e.message.contains('string-ceiling tag'), isTrue);
      }
      final short = bytes.sublist(0, bytes.length - 2);
      expect(() => deserialise(short), throwsA(isA<DeserialiseError>()));
      final as11 = List<int>.of(cut);
      as11[5] = 1;
      expect(deserialise(as11).strMaxBytes, isNull);
    });

    test('a raw byte literal round trips as version 1 3', () {
      for (final max in [null, 16, 0xFFFFFFFF]) {
        final m = _moduleWithRawBytes();
        m.strMaxBytes = max;
        final bytes = serialise(m);
        expect(
          (bytes[4], bytes[5]),
          equals((1, 3)),
          reason: 'a raw-byte literal is written as 1.3',
        );
        final back = deserialise(bytes);
        expect(back.strMaxBytes, equals(max));
        final instr = back.getFunction('bytes')!.instructions[0];
        expect(
          instr.srcs,
          equals([
            OpBytes([0x00, 0x0A, 0x80, 0xFF]),
          ]),
        );
        expect(
          _bytesEqual(serialise(back), bytes),
          isTrue,
          reason: 'a second round trip is byte-identical',
        );
      }
      final m = _moduleWithRawBytes();
      m.getFunction('bytes')!.instructions[0].srcs[0] = OpBytes([]);
      final back = deserialise(serialise(m));
      expect(
        back.getFunction('bytes')!.instructions[0].srcs[0],
        equals(OpBytes([])),
      );
    });

    test('version 1 3 is written only for a raw byte literal', () {
      final m = _makeModule();
      m.addOrReplace(
        IIRFunction(
          name: 's',
          params: [],
          returnType: 'void',
          instructions: [
            IIRInstr(
              op: 'str_const',
              dest: 's',
              srcs: [OpStr('é')],
              typeHint: 'str',
            ),
          ],
        ),
      );
      expect(serialise(m)[5], equals(1));
      m.strMaxBytes = 16;
      expect(serialise(m)[5], equals(2));
    });

    test('no truncation of a version 1 3 stream reads as a module', () {
      for (final max in [null, 5]) {
        final m = _moduleWithRawBytes();
        m.strMaxBytes = max;
        final bytes = serialise(m);
        expect(deserialise(bytes).strMaxBytes, equals(max));
        for (var cut = 0; cut < bytes.length; cut++) {
          expect(
            () => deserialise(bytes.sublist(0, cut)),
            throwsA(isA<DeserialiseError>()),
            reason: '$max: a stream cut to $cut of ${bytes.length} bytes',
          );
        }
      }
    });

    test('a raw byte operand needs version 1 3 and nothing trails it', () {
      for (final max in [null, 16]) {
        final m = _moduleWithRawBytes();
        m.strMaxBytes = max;
        final bytes = serialise(m);
        for (final older in [0, 1, 2]) {
          final patched = List<int>.of(bytes);
          patched[5] = older;
          try {
            deserialise(patched);
            fail('expected an error for 1.$older');
          } on DeserialiseError catch (e) {
            expect(
              e.message.contains('unknown operand kind byte: 5'),
              isTrue,
              reason: '1.$older: ${e.message}',
            );
          }
        }
        final trailing = List<int>.of(bytes)..add(0);
        expect(
          () => deserialise(trailing),
          throwsA(isA<DeserialiseError>()),
          reason: 'a trailing byte after a 1.3 module',
        );
      }
      final bytes = serialise(_moduleWithRawBytes());
      final wrong = List<int>.of(bytes);
      final at = wrong.length - 2;
      wrong[at] = 0x13;
      try {
        deserialise(wrong);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(e.message.contains('string-ceiling tag'), isTrue);
      }
      final wrong2 = List<int>.of(bytes);
      wrong2[wrong2.length - 1] = 2;
      try {
        deserialise(wrong2);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(e.message.contains('presence byte'), isTrue);
      }
      final bytes2 = serialise(_moduleWithRawBytes());
      var at2 = -1;
      for (var i = 0; i + 4 <= bytes2.length; i++) {
        if (bytes2[i] == 0x00 &&
            bytes2[i + 1] == 0x0A &&
            bytes2[i + 2] == 0x80 &&
            bytes2[i + 3] == 0xFF) {
          at2 = i;
          break;
        }
      }
      expect(
        () => deserialise(bytes2.sublist(0, at2 + 2)),
        throwsA(isA<DeserialiseError>()),
      );
    });

    test('round trip module name and language', () {
      final module = _makeModule();
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      expect(recovered.name, equals('test.bas'));
      expect(recovered.language, equals('basic'));
    });

    test('round trip entry point some', () {
      final module = _makeModule();
      module.entryPoint = 'main';
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      expect(recovered.entryPoint, equals('main'));
    });

    test('round trip entry point none', () {
      final module = _makeModule();
      module.entryPoint = null;
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      expect(recovered.entryPoint, isNull);
    });

    test('round trip function structure', () {
      final module = _makeModule();
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      final fn = recovered.getFunction('add')!;
      expect(fn.params, equals([('a', 'u8'), ('b', 'u8')]));
      expect(fn.returnType, equals('u8'));
      expect(fn.instructions.length, equals(2));
      expect(fn.typeStatus, equals(FunctionTypeStatus.FullyTyped));
    });

    test('round trip int operand', () {
      final module = IIRModule(name: 't', language: 'x');
      module.entryPoint = null;
      final fn = IIRFunction(
        name: 'const_fn',
        params: [],
        returnType: 'i32',
        instructions: [
          IIRInstr(op: 'const', dest: 'v', srcs: [OpInt(-42)], typeHint: 'i32'),
        ],
      );
      module.addOrReplace(fn);
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      final instr = recovered.getFunction('const_fn')!.instructions[0];
      expect(instr.srcs[0], equals(OpInt(-42)));
    });

    test('round trip float operand', () {
      final module = IIRModule(name: 't', language: 'x');
      module.entryPoint = null;
      final fn = IIRFunction(
        name: 'f',
        params: [],
        returnType: 'f64',
        instructions: [
          IIRInstr(
            op: 'const',
            dest: 'v',
            srcs: [OpFloat(3.14)],
            typeHint: 'f64',
          ),
        ],
      );
      module.addOrReplace(fn);
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      final instr = recovered.getFunction('f')!.instructions[0];
      final v = instr.srcs[0];
      expect(v, isA<OpFloat>());
      expect(((v as OpFloat).value - 3.14).abs() < 1e-10, isTrue);
    });

    test('round trip bool operand', () {
      final module = IIRModule(name: 't', language: 'x');
      module.entryPoint = null;
      final fn = IIRFunction(
        name: 'f',
        params: [],
        returnType: 'bool',
        instructions: [
          IIRInstr(
            op: 'const',
            dest: 'v',
            srcs: [OpBool(true)],
            typeHint: 'bool',
          ),
        ],
      );
      module.addOrReplace(fn);
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      final instr = recovered.getFunction('f')!.instructions[0];
      expect(instr.srcs[0], equals(OpBool(true)));
    });

    test('invalid magic returns error', () {
      final bad = [0x42, 0x41, 0x44, 0x00, 0x78, 0x78, 0x78, 0x78];
      try {
        deserialise(bad);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(e.message.contains('magic'), isTrue);
      }
    });

    test('profiling fields are reset on round trip', () {
      final module = _makeModule();
      final fn = module.getFunction('add')!;
      fn.instructions[0].recordObservation('u8');
      expect(fn.instructions[0].observationCount, equals(1));

      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      expect(
        recovered.getFunction('add')!.instructions[0].observationCount,
        equals(0),
      );
    });

    test('round trip export no alias', () {
      final module = _makeModule();
      module.entryPoint = null;
      module.exports.add(IIRExport('add'));
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      expect(recovered.exports.length, equals(1));
      expect(recovered.exports[0].functionName, equals('add'));
      expect(recovered.exports[0].alias, isNull);
      expect(recovered.exports[0].publicName(), equals('add'));
    });

    test('round trip export with alias', () {
      final module = _makeModule();
      module.entryPoint = null;
      module.exports.add(IIRExport('add').withAlias('public_add'));
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      expect(recovered.exports.length, equals(1));
      expect(recovered.exports[0].functionName, equals('add'));
      expect(recovered.exports[0].alias, equals('public_add'));
      expect(recovered.exports[0].publicName(), equals('public_add'));
    });

    test('round trip multiple exports', () {
      final module = IIRModule(name: 't', language: 'x');
      module.entryPoint = null;
      for (final name in ['foo', 'bar', 'baz']) {
        module.addOrReplace(
          IIRFunction(
            name: name,
            params: [],
            returnType: 'void',
            instructions: [
              IIRInstr(op: 'ret_void', dest: null, srcs: [], typeHint: 'void'),
            ],
          ),
        );
        module.exports.add(IIRExport(name));
      }
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      expect(recovered.exports.length, equals(3));
      final names = [for (final e in recovered.exports) e.publicName()];
      expect(names, equals(['foo', 'bar', 'baz']));
    });

    test('round trip import no alias no params', () {
      final module = IIRModule(name: 'main', language: 'twig');
      module.entryPoint = null;
      module.imports.add(IIRImport('math', 'sqrt', 'f64'));
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      expect(recovered.imports.length, equals(1));
      final imp = recovered.imports[0];
      expect(imp.moduleName, equals('math'));
      expect(imp.functionName, equals('sqrt'));
      expect(imp.localAlias, isNull);
      expect(imp.paramTypes, equals(<String>[]));
      expect(imp.returnType, equals('f64'));
      expect(imp.localName(), equals('sqrt'));
    });

    test('round trip import with alias and params', () {
      final module = IIRModule(name: 'main', language: 'twig');
      module.entryPoint = null;
      module.imports.add(
        IIRImport(
          'math',
          'add',
          'i64',
        ).withLocalAlias('math_add').withParams(['i64', 'i64']),
      );
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      final imp = recovered.imports[0];
      expect(imp.localAlias, equals('math_add'));
      expect(imp.paramTypes, equals(['i64', 'i64']));
      expect(imp.returnType, equals('i64'));
      expect(imp.localName(), equals('math_add'));
    });

    test('round trip module with both exports and imports', () {
      final module = IIRModule(name: 'app', language: 'twig');
      module.addOrReplace(
        IIRFunction(
          name: 'main',
          params: [],
          returnType: 'void',
          instructions: [
            IIRInstr(op: 'ret_void', dest: null, srcs: [], typeHint: 'void'),
          ],
        ),
      );
      module.exports.add(IIRExport('main').withAlias('start'));
      module.imports.add(IIRImport('io', 'print', 'void').withParams(['str']));
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      expect(recovered.exports.length, equals(1));
      expect(recovered.exports[0].publicName(), equals('start'));
      expect(recovered.imports.length, equals(1));
      expect(recovered.imports[0].functionName, equals('print'));
    });

    test('round trip empty exports and imports', () {
      final module = _makeModule();
      module.entryPoint = null;
      expect(module.exports.isEmpty, isTrue);
      expect(module.imports.isEmpty, isTrue);
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      expect(recovered.exports.isEmpty, isTrue);
      expect(recovered.imports.isEmpty, isTrue);
    });

    test('str operand round trips', () {
      final module = IIRModule(name: 't', language: 'x');
      module.entryPoint = null;
      final fn = IIRFunction(
        name: 'f',
        params: [('v', 'i64')],
        returnType: 'void',
        instructions: [
          IIRInstr(
            op: 'global_store',
            dest: null,
            srcs: [OpStr('counter'), OpVar('v')],
            typeHint: 'void',
          ),
        ],
      );
      module.addOrReplace(fn);
      final bytes = serialise(module);
      final recovered = deserialise(bytes);
      final srcs = recovered.getFunction('f')!.instructions[0].srcs;
      expect(srcs[0], equals(OpStr('counter')));
      expect(srcs[1], equals(OpVar('v')));
    });

    test('version 10 accepted with empty exports imports', () {
      final module = IIRModule(name: 'legacy', language: 'basic');
      module.entryPoint = null;
      final bytes = List<int>.of(serialise(module));
      bytes[5] = 0;
      final truncated = bytes.sublist(0, bytes.length - 10);
      final recovered = deserialise(truncated);
      expect(recovered.name, equals('legacy'));
      expect(recovered.exports.isEmpty, isTrue);
      expect(recovered.imports.isEmpty, isTrue);
    });

    test('unsupported version returns error', () {
      final module = IIRModule(name: 't', language: 'x');
      module.entryPoint = null;
      final bytes = List<int>.of(serialise(module));
      bytes[5] = 9;
      try {
        deserialise(bytes);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(e.message.contains('unsupported version'), isTrue);
      }
      bytes[5] = 4;
      try {
        deserialise(bytes);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(e.message.contains('supported: 1.0, 1.1, 1.2, 1.3'), isTrue);
      }
    });
  });
}
