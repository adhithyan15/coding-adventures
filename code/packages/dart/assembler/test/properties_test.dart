/// Property tests for the assembler lane over the in-lane `pbt`
/// package: bit-layout laws, case/space invariance, and label
/// accounting. Fixed seeds.
library;

import 'package:coding_adventures_assembler/assembler.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _dpMnemonics = [
  'ADD',
  'SUB',
  'AND',
  'ORR',
  'EOR',
  'RSB',
  'MOV',
  'CMP',
];

int field(int word, int shift, int mask) => (word >> shift) & mask;

void main() {
  group('properties', () {
    test('data processing layout holds', () {
      check(
        'dp-layout',
        checkProperty<BigInt>(
          BigInt.from(1401),
          PbtOptions(numTests: 500, seed: BigInt.from(1401)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1000000)).sample(rng),
          (n) {
            final v = n.toInt();
            final mnemonic = _dpMnemonics[v % _dpMnemonics.length];
            final rd = (v ~/ 8) % 16;
            final rn = (v ~/ 128) % 16;
            final useImm = (v ~/ 2048) % 2 == 0;
            final imm = (v ~/ 4096) % 5000;
            final rm = (v ~/ 4096) % 16;
            final suffixS = (v ~/ 65536) % 2 == 0;
            final mn = suffixS && mnemonic != 'CMP' ? '${mnemonic}S' : mnemonic;
            final op2 = useImm ? '#$imm' : 'R$rm';
            final src = mnemonic == 'MOV'
                ? '$mn R$rd, $op2'
                : mnemonic == 'CMP'
                    ? '$mn R$rn, $op2'
                    : '$mn R$rd, R$rn, $op2';
            final asm = Assembler();
            final word = asm.encode(asm.parse(src))[0];
            if (field(word, 28, 0xF) != 0xE) return false;
            if (field(word, 25, 0x1) != (useImm ? 1 : 0)) {
              return false;
            }
            final wantS = (mnemonic == 'CMP' || suffixS) ? 1 : 0;
            if (field(word, 20, 0x1) != wantS) return false;
            if (field(word, 16, 0xF) != (mnemonic == 'MOV' ? 0 : rn)) {
              return false;
            }
            if (field(word, 12, 0xF) != (mnemonic == 'CMP' ? 0 : rd)) {
              return false;
            }
            final wantOp2 = useImm ? imm & 0xFFF : rm & 0xF;
            final gotOp2 = useImm ? field(word, 0, 0xFFF) : field(word, 0, 0xF);
            return gotOp2 == wantOp2;
          },
        ),
      );
    });

    test('ldr str layout holds', () {
      check(
        'mem-layout',
        checkProperty<BigInt>(
          BigInt.from(1402),
          PbtOptions(numTests: 300, seed: BigInt.from(1402)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1000000)).sample(rng),
          (n) {
            final v = n.toInt();
            final load = v % 2 == 0;
            final rd = (v ~/ 2) % 16;
            final rn = (v ~/ 32) % 16;
            final src = '${load ? 'LDR' : 'STR'} R$rd, [R$rn]';
            final asm = Assembler();
            final word = asm.encode(asm.parse(src))[0];
            if (field(word, 28, 0xF) != 0xE) return false;
            if (field(word, 26, 0x3) != 0x1) return false;
            if (field(word, 20, 0x1) != (load ? 1 : 0)) {
              return false;
            }
            if (field(word, 16, 0xF) != rn) return false;
            if (field(word, 12, 0xF) != rd) return false;
            return field(word, 0, 0xFFF) == 0;
          },
        ),
      );
    });

    test('case and space are insignificant', () {
      check(
        'canon-law',
        checkProperty<BigInt>(
          BigInt.from(1403),
          PbtOptions(numTests: 300, seed: BigInt.from(1403)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1000000)).sample(rng),
          (n) {
            final v = n.toInt();
            final rd = v % 16;
            final imm = (v ~/ 16) % 4096;
            String flip(String s) {
              final out = StringBuffer();
              for (var i = 0; i < s.length; i++) {
                final c = s[i];
                out.write(i.isEven ? c.toLowerCase() : c.toUpperCase());
              }
              return out.toString();
            }

            final a = Assembler().parse('MOV R$rd, #$imm');
            final b = Assembler().parse(' ${flip('mov')}  R$rd ,  #$imm ');
            if (a.length != 1 || b.length != 1) return false;
            return a[0] == b[0];
          },
        ),
      );
    });

    test('labels count preceding instructions', () {
      check(
        'label-law',
        checkProperty<BigInt>(
          BigInt.from(1404),
          PbtOptions(numTests: 200, seed: BigInt.from(1404)),
          (rng) => Gen.integer(BigInt.from(2), BigInt.from(12)).sample(rng),
          (n) {
            final k = n.toInt();
            final lines = <String>[];
            for (var i = 0; i < k; i++) {
              lines.add('L$i:');
              lines.add('MOV R${i % 16}, #$i');
            }
            final asm = Assembler();
            final instructions = asm.parse(lines.join('\n'));
            if (instructions.length != 2 * k) return false;
            for (var i = 0; i < k; i++) {
              if (asm.labels['L$i'] != i) return false;
            }
            // Labels emit nothing.
            return asm.encode(instructions).length == k;
          },
        ),
      );
    });

    test('parse is deterministic', () {
      check(
        'parse-det',
        checkProperty<BigInt>(
          BigInt.from(1405),
          PbtOptions(numTests: 200, seed: BigInt.from(1405)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(1000000)).sample(rng),
          (n) {
            final v = n.toInt();
            final src = 'MOV R${v % 16}, #${v % 5000}\n'
                'ADD R${(v ~/ 16) % 16}, R0, R1 ; c\n'
                'L${v % 100}:\n'
                'NOP';
            final a = Assembler().parse(src);
            final b = Assembler().parse(src);
            if (a.length != b.length) return false;
            for (var i = 0; i < a.length; i++) {
              if (a[i] != b[i]) return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
