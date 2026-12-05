/// Port of the reference `assembler` suite (27 tests). The
/// reference's private `parse_register`/`parse_immediate` unit tests
/// port as behavioral mirrors through real parses, never as new API.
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
  group('registers', () {
    test('parse register', () {
      // Behavioral pins through MOV Rd.
      ArmInstruction only(String src) {
        final asm = Assembler();
        final instructions = asm.parse(src);
        expect(instructions.length, equals(1));
        return instructions[0];
      }

      expect(asDataProcessing(only('MOV R0, #1')).rd, equals(0));
      expect(asDataProcessing(only('MOV R15, #1')).rd, equals(15));
      final sp = asDataProcessing(only('ADD SP, LR, PC'));
      expect(sp.rd, equals(13));
      expect(sp.rn, equals(14));
      expect(sp.operand2, equals(const RegisterOperand(15)));
      // Out of range.
      expect(() => Assembler().parse('MOV R16, #1'),
          throwsA(isA<InvalidRegister>()));
      // Not a register.
      expect(() => Assembler().parse('MOV X0, #1'),
          throwsA(isA<InvalidRegister>()));
    });

    test('parse register case insensitive', () {
      final asm = Assembler();
      final lower = asDataProcessing(asm.parse('mov r0, #1')[0]);
      expect(lower.rd, equals(0));
      final regs = asDataProcessing(asm.parse('ADD sp, lr, pc')[0]);
      expect(regs.rd, equals(13));
      expect(regs.rn, equals(14));
      expect(regs.operand2, equals(const RegisterOperand(15)));
    });
  });

  group('immediates', () {
    test('parse immediate decimal', () {
      ImmediateOperand immOf(String src) {
        final asm = Assembler();
        final dp = asDataProcessing(asm.parse(src)[0]);
        final operand2 = dp.operand2;
        if (operand2 is! ImmediateOperand) {
          fail('Expected Immediate, got $operand2');
        }
        return operand2;
      }

      expect(immOf('MOV R0, #42').value, equals(42));
      expect(immOf('MOV R0, #0').value, equals(0));
      expect(immOf('MOV R0, #255').value, equals(255));
    });

    test('parse immediate hex', () {
      ImmediateOperand immOf(String src) {
        final asm = Assembler();
        final dp = asDataProcessing(asm.parse(src)[0]);
        final operand2 = dp.operand2;
        if (operand2 is! ImmediateOperand) {
          fail('Expected Immediate, got $operand2');
        }
        return operand2;
      }

      expect(immOf('MOV R0, #0xFF').value, equals(255));
      expect(immOf('MOV R0, #0x10').value, equals(16));
    });

    test('parse immediate no hash', () {
      // The bare-number form is accepted by the immediate parser but
      // unreachable through operands (non-# text routes to registers,
      // where "42" is not a register): behaviorally it is a parse
      // error naming the operand.
      expect(
          () => Assembler().parse('MOV R0, 42'),
          throwsA(isA<ParseError>().having((e) => e.message, 'message',
              equals('Cannot parse operand: 42'))));
    });
  });

  group('parsing', () {
    test('parse mov immediate', () {
      final asm = Assembler();
      final instructions = asm.parse('MOV R0, #42');
      expect(instructions.length, equals(1));
      final dp = asDataProcessing(instructions[0]);
      expect(dp.opcode, equals(ArmOpcode.mov));
      expect(dp.rd, equals(0));
      expect(dp.operand2, equals(const ImmediateOperand(42)));
    });

    test('parse add registers', () {
      final asm = Assembler();
      final instructions = asm.parse('ADD R2, R0, R1');
      expect(instructions.length, equals(1));
      final dp = asDataProcessing(instructions[0]);
      expect(dp.opcode, equals(ArmOpcode.add));
      expect(dp.rd, equals(2));
      expect(dp.rn, equals(0));
      expect(dp.operand2, equals(const RegisterOperand(1)));
    });

    test('parse sub', () {
      final asm = Assembler();
      final instructions = asm.parse('SUB R3, R1, R2');
      final dp = asDataProcessing(instructions[0]);
      expect(dp.opcode, equals(ArmOpcode.sub));
    });

    test('parse cmp', () {
      final asm = Assembler();
      final instructions = asm.parse('CMP R0, R1');
      final dp = asDataProcessing(instructions[0]);
      expect(dp.opcode, equals(ArmOpcode.cmp));
      expect(dp.rd, isNull); // CMP has no destination.
      expect(dp.setFlags, isTrue); // CMP always sets flags.
    });

    test('parse ldr', () {
      final asm = Assembler();
      final instructions = asm.parse('LDR R0, [R1]');
      final instr = instructions[0];
      if (instr is! Load) {
        fail('Expected Load, got $instr');
      }
      expect(instr.rd, equals(0));
      expect(instr.rn, equals(1));
    });

    test('parse str', () {
      final asm = Assembler();
      final instructions = asm.parse('STR R0, [R1]');
      final instr = instructions[0];
      if (instr is! Store) {
        fail('Expected Store, got $instr');
      }
      expect(instr.rd, equals(0));
      expect(instr.rn, equals(1));
    });

    test('parse nop', () {
      final asm = Assembler();
      final instructions = asm.parse('NOP');
      expect(instructions[0], equals(const Nop()));
    });

    test('parse label', () {
      final asm = Assembler();
      final instructions = asm.parse('loop:');
      expect(instructions[0], equals(const Label('loop')));
      expect(asm.labels['loop'], equals(0));
    });

    test('parse comments stripped', () {
      final asm = Assembler();
      final instructions = asm.parse('MOV R0, #1 ; load one');
      expect(instructions.length, equals(1));
    });

    test('parse empty lines skipped', () {
      final asm = Assembler();
      final instructions = asm.parse('\n\nMOV R0, #1\n\n');
      expect(instructions.length, equals(1));
    });

    test('parse multiple instructions', () {
      final asm = Assembler();
      final instructions =
          asm.parse('MOV R0, #10\nMOV R1, #20\nADD R2, R0, R1');
      expect(instructions.length, equals(3));
    });

    test('unknown mnemonic', () {
      final asm = Assembler();
      expect(() => asm.parse('BLAH R0, R1'), throwsA(isA<UnknownMnemonic>()));
    });
  });

  group('encoding', () {
    test('encode mov immediate', () {
      final asm = Assembler();
      final instructions = asm.parse('MOV R0, #42');
      final binary = asm.encode(instructions);
      expect(binary.length, equals(1));

      // Verify the encoding manually:
      // cond=0xE, I=1, opcode=MOV(0xD), S=0, Rn=0, Rd=0, imm=42
      final word = binary[0];
      final cond = (word >> 28) & 0xF;
      final iBit = (word >> 25) & 0x1;
      final opcode = (word >> 21) & 0xF;
      final rd = (word >> 12) & 0xF;
      final imm = word & 0xFFF;

      expect(cond, equals(0xE)); // Always execute.
      expect(iBit, equals(1)); // Immediate operand.
      expect(opcode, equals(0xD)); // MOV.
      expect(rd, equals(0)); // R0.
      expect(imm, equals(42)); // #42.
    });

    test('encode add registers', () {
      final asm = Assembler();
      final instructions = asm.parse('ADD R2, R0, R1');
      final binary = asm.encode(instructions);
      expect(binary.length, equals(1));

      final word = binary[0];
      final cond = (word >> 28) & 0xF;
      final iBit = (word >> 25) & 0x1;
      final opcode = (word >> 21) & 0xF;
      final rn = (word >> 16) & 0xF;
      final rd = (word >> 12) & 0xF;
      final rm = word & 0xF;

      expect(cond, equals(0xE)); // Always.
      expect(iBit, equals(0)); // Register operand.
      expect(opcode, equals(0x4)); // ADD.
      expect(rn, equals(0)); // R0.
      expect(rd, equals(2)); // R2.
      expect(rm, equals(1)); // R1.
    });

    test('encode nop', () {
      final asm = Assembler();
      final instructions = asm.parse('NOP');
      final binary = asm.encode(instructions);
      expect(binary.length, equals(1));
      expect(binary[0], equals(0xE1A00000)); // Standard ARM NOP.
    });

    test('encode ldr', () {
      final asm = Assembler();
      final instructions = asm.parse('LDR R0, [R1]');
      final binary = asm.encode(instructions);
      expect(binary.length, equals(1));

      final word = binary[0];
      // LDR has bit 20 set (load), bits 27-26 = 01.
      final loadBit = (word >> 20) & 0x1;
      expect(loadBit, equals(1));
    });

    test('encode str', () {
      final asm = Assembler();
      final instructions = asm.parse('STR R0, [R1]');
      final binary = asm.encode(instructions);
      expect(binary.length, equals(1));

      final word = binary[0];
      // STR has bit 20 clear (store).
      final loadBit = (word >> 20) & 0x1;
      expect(loadBit, equals(0));
    });

    test('encode labels produce no binary', () {
      final asm = Assembler();
      final instructions = asm.parse('start:\nMOV R0, #1');
      final binary = asm.encode(instructions);
      // Label produces no binary, only MOV does.
      expect(binary.length, equals(1));
    });

    test('full program', () {
      const source = 'MOV R0, #10\n'
          'MOV R1, #20\n'
          'ADD R2, R0, R1\n'
          'STR R2, [R3]\n';
      final asm = Assembler();
      final instructions = asm.parse(source);
      final binary = asm.encode(instructions);
      expect(binary.length, equals(4));
    });
  });

  group('errors', () {
    test('assembler error display', () {
      const err = UnknownMnemonic('BLAH');
      expect(err.toString(), equals('Unknown mnemonic: BLAH'));
    });

    test('invalid register error', () {
      final asm = Assembler();
      expect(() => asm.parse('MOV X0, #1'), throwsA(isA<InvalidRegister>()));
    });

    test('wrong operand count', () {
      final asm = Assembler();
      expect(
          () => asm.parse('ADD R0, R1'), throwsA(isA<InvalidOperandCount>()));
    });
  });
}
