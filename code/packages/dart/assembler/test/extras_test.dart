/// Coverage-closing extras: error texts, S-suffixes, all opcodes,
/// immediate/register edges, label accounting, and equality.
library;

import 'package:coding_adventures_assembler/assembler.dart';
import 'package:test/test.dart';

DataProcessing asDataProcessing(ArmInstruction instr) {
  if (instr is! DataProcessing) {
    fail('Expected DataProcessing, got $instr');
  }
  return instr;
}

void main() {
  group('error texts', () {
    test('all variants render', () {
      expect(
          const UnknownMnemonic('X').toString(), equals('Unknown mnemonic: X'));
      expect(
          const InvalidRegister('Y').toString(), equals('Invalid register: Y'));
      expect(const InvalidImmediate('Z').toString(),
          equals('Invalid immediate: Z'));
      expect(
          const InvalidOperandCount(mnemonic: 'ADD', expected: 3, got: 1)
              .toString(),
          equals('ADD: expected 3 operands, got 1'));
      expect(const ParseError('m').toString(), equals('Parse error: m'));
    });

    test('errors compare and hash', () {
      expect(const UnknownMnemonic('A') == const UnknownMnemonic('A'), isTrue);
      expect(const UnknownMnemonic('A') == const UnknownMnemonic('B'), isFalse);
      expect(const UnknownMnemonic('A') == const ParseError('A'), isFalse);
      expect(const UnknownMnemonic('A') == 'A', isFalse);
      expect(const UnknownMnemonic('A').hashCode,
          equals(const UnknownMnemonic('A').hashCode));
      expect(const InvalidRegister('r').hashCode,
          equals(const InvalidRegister('r').hashCode));
      expect(const InvalidImmediate('i').hashCode,
          equals(const InvalidImmediate('i').hashCode));
      expect(
          const InvalidOperandCount(mnemonic: 'M', expected: 1, got: 2)
                  .hashCode ==
              const InvalidOperandCount(mnemonic: 'M', expected: 1, got: 2)
                  .hashCode,
          isTrue);
      expect(
          const InvalidOperandCount(mnemonic: 'M', expected: 1, got: 2) ==
              const InvalidOperandCount(mnemonic: 'M', expected: 1, got: 3),
          isFalse);
      expect(const ParseError('p').hashCode,
          equals(const ParseError('p').hashCode));
    });

    test('unknown mnemonic is uppercased in the error', () {
      try {
        Assembler().parse('blah R0');
        fail('expected UnknownMnemonic');
      } on UnknownMnemonic catch (e) {
        expect(e.mnemonic, equals('BLAH'));
        expect(e.toString(), equals('Unknown mnemonic: BLAH'));
      }
    });

    test('operand count details', () {
      try {
        Assembler().parse('MOV R0');
        fail('expected InvalidOperandCount');
      } on InvalidOperandCount catch (e) {
        expect(e.mnemonic, equals('MOV'));
        expect(e.expected, equals(2));
        expect(e.got, equals(1));
      }
    });

    test('ldr base error shows stripped base', () {
      try {
        Assembler().parse('LDR R0, [X0]');
        fail('expected InvalidRegister');
      } on InvalidRegister catch (e) {
        expect(e.register, equals('X0'));
      }
    });

    test('bad immediate error', () {
      try {
        Assembler().parse('MOV R0, #xyz');
        fail('expected InvalidImmediate');
      } on InvalidImmediate catch (e) {
        expect(e.value, equals('#xyz'));
      }
    });
  });

  group('suffixes and opcodes', () {
    test('s suffix sets flags', () {
      for (final pair in [
        ('ADDS R0, R1, R2', ArmOpcode.add),
        ('SUBS R0, R1, R2', ArmOpcode.sub),
        ('ANDS R0, R1, R2', ArmOpcode.and),
        ('ORRS R0, R1, R2', ArmOpcode.orr),
        ('EORS R0, R1, R2', ArmOpcode.eor),
        ('RSBS R0, R1, R2', ArmOpcode.rsb),
        ('MOVS R0, #1', ArmOpcode.mov),
      ]) {
        final dp = asDataProcessing(Assembler().parse(pair.$1)[0]);
        expect(dp.opcode, equals(pair.$2), reason: pair.$1);
        expect(dp.setFlags, isTrue, reason: pair.$1);
      }
      // Without S: no flags.
      final plain = asDataProcessing(Assembler().parse('ADD R0, R1, R2')[0]);
      expect(plain.setFlags, isFalse);
      final mov = asDataProcessing(Assembler().parse('MOV R0, #1')[0]);
      expect(mov.setFlags, isFalse);
    });

    test('eor rsb orr and encode', () {
      for (final entry in {
        'EOR R0, R1, R2': 0x1,
        'RSB R0, R1, R2': 0x3,
        'ORR R0, R1, R2': 0xC,
        'AND R0, R1, R2': 0x0,
      }.entries) {
        final asm = Assembler();
        final word = asm.encode(asm.parse(entry.key))[0];
        expect((word >> 21) & 0xF, equals(entry.value), reason: entry.key);
      }
    });

    test('opcode values', () {
      expect(ArmOpcode.and.value, equals(0x0));
      expect(ArmOpcode.eor.value, equals(0x1));
      expect(ArmOpcode.sub.value, equals(0x2));
      expect(ArmOpcode.rsb.value, equals(0x3));
      expect(ArmOpcode.add.value, equals(0x4));
      expect(ArmOpcode.cmp.value, equals(0xA));
      expect(ArmOpcode.orr.value, equals(0xC));
      expect(ArmOpcode.mov.value, equals(0xD));
    });

    test('cmp takes immediates', () {
      final dp = asDataProcessing(Assembler().parse('CMP R0, #5')[0]);
      expect(dp.operand2, equals(const ImmediateOperand(5)));
      expect(dp.setFlags, isTrue);
    });

    test('mov takes registers', () {
      final dp = asDataProcessing(Assembler().parse('MOV R0, R1')[0]);
      expect(dp.operand2, equals(const RegisterOperand(1)));
      expect(dp.rn, isNull);
    });
  });

  group('immediates and registers', () {
    test('lowercase hex digits', () {
      final dp = asDataProcessing(Assembler().parse('MOV R0, #0xff')[0]);
      expect(dp.operand2, equals(const ImmediateOperand(255)));
      final mixed = asDataProcessing(Assembler().parse('MOV R0, #0xAb')[0]);
      expect(mixed.operand2, equals(const ImmediateOperand(0xAB)));
    });

    test('cmp invalid register', () {
      expect(() => Assembler().parse('CMP X0, R1'),
          throwsA(isA<InvalidRegister>()));
    });

    test('equality arms', () {
      expect(const Store(rd: 1, rn: 2) == const Store(rd: 1, rn: 2), isTrue);
      expect(const Load(rd: 0, rn: 1).hashCode,
          equals(const Load(rd: 0, rn: 1).hashCode));
      expect(const InvalidRegister('a') == const InvalidRegister('a'), isTrue);
      expect(
          const InvalidImmediate('a') == const InvalidImmediate('a'), isTrue);
      expect(const ParseError('a') == const ParseError('a'), isTrue);
    });

    test('immediate spacing and case', () {
      ImmediateOperand immOf(String src) {
        final dp = asDataProcessing(Assembler().parse(src)[0]);
        final operand2 = dp.operand2;
        if (operand2 is! ImmediateOperand) {
          fail('Expected Immediate, got $operand2');
        }
        return operand2;
      }

      expect(immOf('MOV R0, # 42').value, equals(42));
      expect(immOf('MOV R0, #0XFF').value, equals(255));
      expect(immOf('MOV R0, #+5').value, equals(5));
    });

    test('immediate rejects garbage', () {
      for (final src in [
        'MOV R0, #',
        'MOV R0, #0x',
        'MOV R0, #xyz',
        'MOV R0, #-5',
        'MOV R0, #4294967296',
        'MOV R0, #0x1FFFFFFFF',
        'MOV R0, #4 2',
      ]) {
        expect(() => Assembler().parse(src), throwsA(isA<InvalidImmediate>()),
            reason: src);
      }
    });

    test('register edges', () {
      int rdOf(String src) => asDataProcessing(Assembler().parse(src)[0]).rd!;
      expect(rdOf('MOV R007, #1'), equals(7));
      expect(rdOf('MOV  R0  , #1'), equals(0));
      expect(rdOf('MOV SP, #1'), equals(13));
      for (final src in [
        'MOV R, #1',
        'MOV R-1, #1',
        'MOV R 1, #1',
        'MOV RR1, #1',
      ]) {
        expect(() => Assembler().parse(src), throwsA(isA<InvalidRegister>()),
            reason: src);
      }
    });
  });

  group('labels and comments', () {
    test('label addresses count instructions', () {
      final asm = Assembler();
      asm.parse('MOV R0, #1\nmid:\nMOV R1, #2\nend:');
      expect(asm.labels['mid'], equals(1));
      expect(asm.labels['end'], equals(2));
    });

    test('labels accumulate across parses', () {
      final asm = Assembler();
      asm.parse('a:\nMOV R0, #1');
      asm.parse('b:\nMOV R1, #2');
      expect(asm.labels['a'], equals(0));
      // Second parse restarts addresses but keeps old labels.
      expect(asm.labels['b'], equals(0));
    });

    test('later label overwrites', () {
      final asm = Assembler();
      asm.parse('MOV R0, #1\na:\nMOV R1, #2\na:');
      expect(asm.labels['a'], equals(2));
    });

    test('label with spaces', () {
      final asm = Assembler();
      final instructions = asm.parse('  loop:  ');
      expect(instructions[0], equals(const Label('loop')));
    });

    test('slash comments', () {
      final asm = Assembler();
      final instructions =
          asm.parse('MOV R0, #1 // load one\n// full line\nADD R1, R0, R0');
      expect(instructions.length, equals(2));
    });

    test('comment markers combine', () {
      final asm = Assembler();
      final instructions =
          asm.parse('MOV R0, #1 // x ; y\nMOV R1, #2 ; a // b');
      expect(instructions.length, equals(2));
    });

    test('crlf endings', () {
      final asm = Assembler();
      final instructions = asm.parse('MOV R0, #1\r\nMOV R1, #2\r\n');
      expect(instructions.length, equals(2));
    });

    test('tab separated', () {
      final asm = Assembler();
      final instructions = asm.parse('MOV\tR0,\t#1');
      expect(instructions.length, equals(1));
      expect(asDataProcessing(instructions[0]).rd, equals(0));
    });

    test('unicode whitespace splits and trims', () {
      // NEL (U+0085) and NBSP (U+00A0) are Rust White_Space but not
      // Dart-trimmed; the parser must split and trim on both.
      final nel = String.fromCharCode(0x85);
      final nbsp = String.fromCharCode(0xA0);
      final asm = Assembler();
      final instructions = asm.parse('MOV${nel}R0,${nbsp}#1$nbsp');
      expect(instructions.length, equals(1));
      expect(asDataProcessing(instructions[0]).rd, equals(0));
    });

    test('empty and blank sources', () {
      expect(Assembler().parse(''), isEmpty);
      expect(Assembler().parse('   \n\t\n'), isEmpty);
      expect(Assembler().parse('; just a comment'), isEmpty);
    });
  });

  group('quirks', () {
    test('nop ignores operands', () {
      final instructions = Assembler().parse('NOP R0, R1');
      expect(instructions, equals([const Nop()]));
    });

    test('brackets strip repeatedly', () {
      final asm = Assembler();
      final instructions = asm.parse('LDR R0, [[R1]]');
      final instr = instructions[0];
      if (instr is! Load) {
        fail('Expected Load, got $instr');
      }
      expect(instr.rn, equals(1));
    });

    test('ldr allows bare base', () {
      // No brackets required by the parser.
      final asm = Assembler();
      final instructions = asm.parse('LDR R0, R1');
      final instr = instructions[0];
      if (instr is! Load) {
        fail('Expected Load, got $instr');
      }
      expect(instr.rn, equals(1));
    });

    test('unbadged operand count errors', () {
      expect(
          () => Assembler().parse('MOV'), throwsA(isA<InvalidOperandCount>()));
      expect(() => Assembler().parse('CMP R0'),
          throwsA(isA<InvalidOperandCount>()));
      expect(() => Assembler().parse('LDR R0'),
          throwsA(isA<InvalidOperandCount>()));
      expect(() => Assembler().parse('STR R0, R1, R2'),
          throwsA(isA<InvalidOperandCount>()));
    });
  });

  group('equality', () {
    test('instructions compare', () {
      const a = DataProcessing(
        opcode: ArmOpcode.add,
        rd: 2,
        rn: 0,
        operand2: RegisterOperand(1),
        setFlags: false,
      );
      const b = DataProcessing(
        opcode: ArmOpcode.add,
        rd: 2,
        rn: 0,
        operand2: RegisterOperand(1),
        setFlags: false,
      );
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(
          a ==
              const DataProcessing(
                opcode: ArmOpcode.sub,
                rd: 2,
                rn: 0,
                operand2: RegisterOperand(1),
                setFlags: false,
              ),
          isFalse);
      expect(
          a ==
              const DataProcessing(
                opcode: ArmOpcode.add,
                rd: 3,
                rn: 0,
                operand2: RegisterOperand(1),
                setFlags: false,
              ),
          isFalse);
      expect(
          a ==
              const DataProcessing(
                opcode: ArmOpcode.add,
                rd: 2,
                rn: 1,
                operand2: RegisterOperand(1),
                setFlags: false,
              ),
          isFalse);
      expect(
          a ==
              const DataProcessing(
                opcode: ArmOpcode.add,
                rd: 2,
                rn: 0,
                operand2: RegisterOperand(2),
                setFlags: false,
              ),
          isFalse);
      expect(
          a ==
              const DataProcessing(
                opcode: ArmOpcode.add,
                rd: 2,
                rn: 0,
                operand2: RegisterOperand(1),
                setFlags: true,
              ),
          isFalse);
      expect(a == const Nop(), isFalse);
      expect(const Load(rd: 0, rn: 1) == const Load(rd: 0, rn: 1), isTrue);
      expect(const Load(rd: 0, rn: 1) == const Load(rd: 0, rn: 2), isFalse);
      expect(const Load(rd: 0, rn: 1) == const Store(rd: 0, rn: 1), isFalse);
      expect(
          const Store(rd: 0, rn: 1).hashCode ==
              const Store(rd: 0, rn: 1).hashCode,
          isTrue);
      expect(const Nop() == const Nop(), isTrue);
      expect(const Nop().hashCode, equals(const Nop().hashCode));
      expect(const Label('a') == const Label('a'), isTrue);
      expect(const Label('a') == const Label('b'), isFalse);
      expect(const Label('a').hashCode, equals(const Label('a').hashCode));
      expect(const RegisterOperand(1) == const RegisterOperand(2), isFalse);
      expect(const ImmediateOperand(1).hashCode,
          equals(const ImmediateOperand(1).hashCode));
      expect(a == 'x', isFalse);
    });
  });

  group('encoding edges', () {
    test('immediate masked to 12 bits', () {
      final asm = Assembler();
      final word = asm.encode(asm.parse('MOV R0, #0x1ABC'))[0];
      expect(word & 0xFFF, equals(0xABC));
    });

    test('unshifted register masked to 4 bits', () {
      // Hand-built: register 0x1F masks to 0xF in operand2.
      const instr = DataProcessing(
        opcode: ArmOpcode.add,
        rd: 0,
        rn: 0,
        operand2: RegisterOperand(0x1F),
        setFlags: false,
      );
      final word = Assembler().encode([instr])[0];
      expect(word & 0xF, equals(0xF));
    });

    test('rd and rn are not masked', () {
      // Hand-built out-of-range registers bleed into neighbors,
      // exactly like the reference encoder.
      const instr = DataProcessing(
        opcode: ArmOpcode.add,
        rd: 0x1F,
        rn: 0x1F,
        operand2: RegisterOperand(0),
        setFlags: false,
      );
      final word = Assembler().encode([instr])[0];
      expect(word, equals(0xE0800000 | (0x1F << 16) | (0x1F << 12)));
    });

    test('s bit placement', () {
      final asm = Assembler();
      final set = asm.encode(asm.parse('ADDS R0, R1, R2'))[0];
      final clear = asm.encode(asm.parse('ADD R0, R1, R2'))[0];
      expect((set >> 20) & 0x1, equals(1));
      expect((clear >> 20) & 0x1, equals(0));
      final cmp = asm.encode(asm.parse('CMP R0, R1'))[0];
      expect((cmp >> 20) & 0x1, equals(1));
      expect((cmp >> 12) & 0xF, equals(0)); // rd defaults to 0
    });

    test('ldr str full words', () {
      final asm = Assembler();
      expect(asm.encode(asm.parse('LDR R0, [R1]'))[0],
          equals(0xE5900000 | (1 << 16) | (0 << 12)));
      expect(asm.encode(asm.parse('STR R2, [R3]'))[0],
          equals(0xE5800000 | (3 << 16) | (2 << 12)));
    });
  });
}
