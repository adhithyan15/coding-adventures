/// Mirrors of the reference `module` tests (21 tests).
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

IIRFunction _makeMain() => IIRFunction(
  name: 'main',
  params: [],
  returnType: 'void',
  instructions: [
    IIRInstr(op: 'ret_void', dest: null, srcs: [], typeHint: 'void'),
  ],
);

IIRModule _moduleWithLiteral(String literal, int? max) {
  final module = IIRModule(name: 'm', language: 'iir');
  module.strMaxBytes = max;
  module.functions.add(
    IIRFunction(
      name: 'main',
      params: [],
      returnType: 'void',
      instructions: [
        IIRInstr(
          op: 'str_const',
          dest: 's',
          srcs: [OpStr(literal)],
          typeHint: 'str',
        ),
        IIRInstr(op: 'ret_void', dest: null, srcs: [], typeHint: 'void'),
      ],
    ),
  );
  return module;
}

IIRFunction _makeFnWithTryCatch(bool landingpadFollowsHandler) {
  final instructions = [
    IIRInstr(
      op: 'catch',
      dest: null,
      srcs: [OpStr('Trap'), OpVar('try_end'), OpVar('handler')],
      typeHint: 'void',
    ),
    IIRInstr(op: 'ret_void', dest: null, srcs: [], typeHint: 'void'),
    IIRInstr(
      op: 'label',
      dest: null,
      srcs: [OpVar('try_end')],
      typeHint: 'void',
    ),
    IIRInstr(
      op: 'label',
      dest: null,
      srcs: [OpVar('handler')],
      typeHint: 'void',
    ),
  ];
  if (landingpadFollowsHandler) {
    instructions.add(
      IIRInstr(
        op: 'landingpad',
        dest: 'exc',
        srcs: [],
        typeHint: 'ref<exception>',
      ),
    );
  }
  instructions.add(
    IIRInstr(op: 'ret_void', dest: null, srcs: [], typeHint: 'void'),
  );

  return IIRFunction(
    name: 'f',
    params: [],
    returnType: 'void',
    instructions: instructions,
  );
}

void main() {
  group('module', () {
    test('a new module names no release', () {
      final module = IIRModule(name: 'p.pl', language: 'perl');
      expect(module.release, isNull);
      module.release = '5.38.0';
      expect(module.release, equals('5.38.0'));
    });

    test('a new module uses the registry string ceiling', () {
      final module = IIRModule(name: 'm', language: 'iir');
      expect(module.strMaxBytes, isNull);
      expect(module.strCeiling(), equals(strMaxBytes));
      expect(strMaxBytes, equals(1073741760));
    });

    test('validate accepts a literal exactly at the ceiling', () {
      expect(
        _moduleWithLiteral('0123456789abcdef', 16).validate().isEmpty,
        isTrue,
      );
      expect(_moduleWithLiteral('é', 2).validate().isEmpty, isTrue);
    });

    test('validate refuses a literal over the ceiling', () {
      final errors = _moduleWithLiteral('0123456789abcdefg', 16).validate();
      expect(errors.length, equals(1), reason: '$errors');
      expect(errors[0].startsWith('StrTooLong'), isTrue, reason: '$errors');
      final errors2 = _moduleWithLiteral('é', 1).validate();
      expect(errors2[0].contains('2-byte'), isTrue, reason: '$errors2');
    });

    test('a raw byte literal counts against the ceiling', () {
      final module = _moduleWithLiteral('', 2);
      module.functions[0].instructions[0].srcs[0] = OpBytes([0xFF, 0x00]);
      expect(module.strCeilingErrors().isEmpty, isTrue);
      module.functions[0].instructions[0].srcs[0] = OpBytes([0xFF, 0x00, 0x80]);
      final errors = module.strCeilingErrors();
      expect(errors.length, equals(1), reason: '$errors');
      expect(errors[0].startsWith('StrTooLong'), isTrue, reason: '$errors');
      expect(errors[0].contains('3-byte'), isTrue, reason: '$errors');
    });

    test('validate refuses a raw byte operand outside str const', () {
      final module = _moduleWithLiteral('', null);
      module.functions[0].instructions[0].srcs[0] = OpBytes([0xFF]);
      expect(module.validate().isEmpty, isTrue, reason: '${module.validate()}');
      module.functions[0].instructions.insert(
        1,
        IIRInstr(
          op: 'global_load',
          dest: 'g',
          srcs: [
            OpBytes([0x78]),
          ],
          typeHint: 'i64',
        ),
      );
      module.functions[0].instructions.insert(
        1,
        IIRInstr(
          op: 'str_const',
          dest: 't',
          srcs: [
            OpStr('a'),
            OpBytes([1]),
          ],
          typeHint: 'str',
        ),
      );
      final errors = module.validate();
      expect(errors.length, equals(2), reason: '$errors');
      expect(
        errors.every((e) => e.startsWith('BytesOperand')),
        isTrue,
        reason: '$errors',
      );
      expect(
        errors[0].contains('"str_const" operand 1'),
        isTrue,
        reason: '$errors',
      );
      expect(
        errors[1].contains('"global_load" operand 0'),
        isTrue,
        reason: '$errors',
      );
    });

    test('str literal errors is the ceiling and the bytes operand checks', () {
      final module = _moduleWithLiteral('0123456789abcdefg', 16);
      module.functions[0].instructions.insert(
        1,
        IIRInstr(
          op: 'call_builtin',
          dest: null,
          srcs: [
            OpBytes([0x72, 0x65, 0x63, 0x6F, 0x72, 0x64]),
          ],
          typeHint: 'void',
        ),
      );
      final literal = module.strLiteralErrors();
      expect(literal.length, equals(2), reason: '$literal');
      expect(
        literal[0].startsWith('StrTooLong') &&
            literal[1].startsWith('BytesOperand'),
        isTrue,
        reason: '$literal',
      );
      expect(module.bytesOperandErrors(), equals(literal.sublist(1)));
      expect(literal.every((e) => module.validate().contains(e)), isTrue);
      expect(_moduleWithLiteral('ok', null).strLiteralErrors().isEmpty, isTrue);
    });

    test('string literal error text is bounded', () {
      final name = 'f' * 2000;
      final bytes = IIRModule(name: 'm', language: 'iir');
      bytes.functions.add(
        IIRFunction(
          name: name,
          params: [],
          returnType: 'void',
          instructions: [
            IIRInstr(
              op: 'call_builtin',
              dest: null,
              srcs: [for (var i = 0; i < 2000; i++) OpBytes([])],
              typeHint: 'void',
            ),
          ],
        ),
      );
      final long = IIRModule(name: 'm' * 2000, language: 'iir');
      long.strMaxBytes = 0;
      long.functions.add(
        IIRFunction(
          name: name,
          params: [],
          returnType: 'void',
          instructions: [
            for (var i = 0; i < 2000; i++)
              IIRInstr(
                op: 'str_const',
                dest: 's',
                srcs: [OpStr('x')],
                typeHint: 'str',
              ),
          ],
        ),
      );
      for (final module in [bytes, long]) {
        final roundTripped = deserialise(serialise(module));
        final errors = roundTripped.strLiteralErrors();
        final text = errors.fold(0, (a, e) => a + e.length);
        expect(
          errors.length <= maxLiteralErrors + 2,
          isTrue,
          reason: '${errors.length} errors',
        );
        expect(text < 8 * 1024, isTrue, reason: '$text bytes of error text');
        final last = errors.last;
        expect(
          last.endsWith('and ${2000 - maxLiteralErrors} more like these'),
          isTrue,
          reason: last,
        );
        expect(errors[0].contains('… (2000 bytes)'), isTrue, reason: errors[0]);
      }
    });

    test('validate refuses a ceiling above the registry one', () {
      final errors = _moduleWithLiteral('', strMaxBytes + 1).validate();
      expect(errors.length, equals(1), reason: '$errors');
      expect(errors[0].startsWith('StrMaxBytes'), isTrue, reason: '$errors');
      expect(_moduleWithLiteral('', strMaxBytes).validate().isEmpty, isTrue);
      expect(
        _moduleWithLiteral('', 0xFFFFFFFF).strCeiling(),
        equals(strMaxBytes),
      );
    });

    test('str ceiling errors is the ceiling part of validate', () {
      final module = _moduleWithLiteral('0123456789abcdefg', 16);
      module.entryPoint = 'lib';
      final ceiling = module.strCeilingErrors();
      expect(ceiling.length, equals(1), reason: '$ceiling');
      expect(ceiling[0].startsWith('StrTooLong'), isTrue, reason: '$ceiling');
      final all = module.validate();
      expect(all.any((e) => e.contains('entry_point')), isTrue, reason: '$all');
      expect(ceiling.every((e) => all.contains(e)), isTrue, reason: '$all');
      module.strMaxBytes = strMaxBytes + 1;
      final ceiling2 = module.strCeilingErrors();
      expect(ceiling2.length, equals(1), reason: '$ceiling2');
      expect(
        ceiling2[0].startsWith('StrMaxBytes'),
        isTrue,
        reason: '$ceiling2',
      );
      module.strMaxBytes = 1;
      module.functions.add(
        IIRFunction(
          name: 'g',
          params: [],
          returnType: 'void',
          instructions: [
            IIRInstr(
              op: 'str_const',
              dest: 't',
              srcs: [OpStr('xy')],
              typeHint: 'str',
            ),
            IIRInstr(
              op: 'str_const',
              dest: 'u',
              srcs: [OpVar('not_a_literal')],
              typeHint: 'str',
            ),
          ],
        ),
      );
      final ceiling3 = module.strCeilingErrors();
      expect(ceiling3.length, equals(2), reason: '$ceiling3');
      expect(ceiling3[1].contains('"g"'), isTrue, reason: '$ceiling3');
      expect(_moduleWithLiteral('', null).strCeilingErrors().isEmpty, isTrue);
    });

    test('new module has main entry', () {
      final module = IIRModule(name: 'test.bas', language: 'basic');
      expect(module.entryPoint, equals('main'));
      expect(module.functions.isEmpty, isTrue);
    });

    test('validate empty module no main', () {
      final module = IIRModule(name: 'test.bas', language: 'basic');
      final errors = module.validate();
      expect(errors.length, equals(1));
      expect(errors[0].contains('main'), isTrue);
    });

    test('validate module with main is clean', () {
      final module = IIRModule(name: 'test.bas', language: 'basic');
      module.addOrReplace(_makeMain());
      expect(module.validate().isEmpty, isTrue);
    });

    test('add or replace replaces existing', () {
      final module = IIRModule(name: 'test.bas', language: 'basic');
      module.addOrReplace(_makeMain());
      final newMain = _makeMain();
      newMain.callCount = 42;
      module.addOrReplace(newMain);
      expect(module.functions.length, equals(1));
      expect(module.functions[0].callCount, equals(42));
    });

    test('validate catches duplicate names', () {
      final module = IIRModule(name: 'test.bas', language: 'basic');
      module.entryPoint = null;
      module.functions.add(_makeMain());
      module.functions.add(_makeMain());
      final errors = module.validate();
      expect(errors.any((e) => e.contains('duplicate')), isTrue);
    });

    test('validate catches undefined label', () {
      final module = IIRModule(name: 'test.bas', language: 'basic');
      module.entryPoint = null;
      final fn = IIRFunction(
        name: 'loop_fn',
        params: [],
        returnType: 'void',
        instructions: [
          IIRInstr(
            op: 'jmp',
            dest: null,
            srcs: [OpVar('loop_start')],
            typeHint: 'void',
          ),
        ],
      );
      module.functions.add(fn);
      final errors = module.validate();
      expect(errors.any((e) => e.contains('loop_start')), isTrue);
    });

    test('validate accepts well formed try catch', () {
      final module = IIRModule(name: 'test.bas', language: 'basic');
      module.entryPoint = null;
      module.functions.add(_makeFnWithTryCatch(true));
      expect(module.validate().isEmpty, isTrue);
    });

    test('validate catches missing landingpad after handler label', () {
      final module = IIRModule(name: 'test.bas', language: 'basic');
      module.entryPoint = null;
      module.functions.add(_makeFnWithTryCatch(false));
      final errors = module.validate();
      expect(
        errors.any((e) => e.contains('landingpad')),
        isTrue,
        reason: 'expected a landingpad error, got: $errors',
      );
    });

    test('validate catches undefined handler label', () {
      final module = IIRModule(name: 'test.bas', language: 'basic');
      module.entryPoint = null;
      final fn = IIRFunction(
        name: 'f',
        params: [],
        returnType: 'void',
        instructions: [
          IIRInstr(
            op: 'catch',
            dest: null,
            srcs: [OpStr('Trap'), OpVar('try_end'), OpVar('nowhere')],
            typeHint: 'void',
          ),
          IIRInstr(
            op: 'label',
            dest: null,
            srcs: [OpVar('try_end')],
            typeHint: 'void',
          ),
          IIRInstr(op: 'ret_void', dest: null, srcs: [], typeHint: 'void'),
        ],
      );
      module.functions.add(fn);
      final errors = module.validate();
      expect(errors.any((e) => e.contains('nowhere')), isTrue);
    });

    test('validate catches undefined try end label', () {
      final module = IIRModule(name: 'test.bas', language: 'basic');
      module.entryPoint = null;
      final fn = IIRFunction(
        name: 'f',
        params: [],
        returnType: 'void',
        instructions: [
          IIRInstr(
            op: 'catch',
            dest: null,
            srcs: [OpStr('Trap'), OpVar('nowhere'), OpVar('handler')],
            typeHint: 'void',
          ),
          IIRInstr(
            op: 'label',
            dest: null,
            srcs: [OpVar('handler')],
            typeHint: 'void',
          ),
          IIRInstr(
            op: 'landingpad',
            dest: 'exc',
            srcs: [],
            typeHint: 'ref<exception>',
          ),
          IIRInstr(op: 'ret_void', dest: null, srcs: [], typeHint: 'void'),
        ],
      );
      module.functions.add(fn);
      final errors = module.validate();
      expect(errors.any((e) => e.contains('nowhere')), isTrue);
    });

    test('get function mut allows updating call count', () {
      final module = IIRModule(name: 'test.bas', language: 'basic');
      module.addOrReplace(_makeMain());
      module.getFunction('main')!.callCount = 5;
      expect(module.getFunction('main')!.callCount, equals(5));
    });
  });
}
