/// Edge tests for `coding_adventures_intel_4004_assembler`: lexer
/// quirks, label rules, the Rust whitespace set, uppercase
/// expansions, panic parity, ORG, numbers, symbols, arity and error
/// precedence, encoding goldens, and an exhaustive mnemonic sweep.
library;

import 'package:coding_adventures_intel_4004_assembler/intel_4004_assembler.dart';
import 'package:test/test.dart';

String _fails(String source) {
  try {
    assemble(source);
  } on AssemblerError catch (error) {
    return error.message;
  }
  fail('expected AssemblerError');
}

void main() {
  group('lexer', () {
    test('crlf matches lf', () {
      const lf = 'ORG 0\nLDM 5\nXCH R2\nHLT\n';
      final crlf = lf.replaceAll('\n', '\r\n');
      expect(assemble(crlf), assemble(lf));
    });

    test('lone cr splits tokens but not lines', () {
      // "\r" is whitespace for tokens but only "\n" ends a line:
      // mnemonic NOP with an ignored "NOP" operand.
      expect(assemble('NOP\rNOP'), [0x00]);
    });

    test('overlapping crlf collapses left to right', () {
      // "\r\r\n" loses only the "\r\n" pair, then splits.
      expect(assemble('HLT\r\r\nHLT'), [0x01, 0x01]);
    });

    test('first semicolon starts the comment', () {
      expect(assemble('HLT ; comment ; more'), [0x01]);
      expect(assemble('; only a comment'), isEmpty);
      expect(assemble('   '), isEmpty);
      expect(assemble(''), isEmpty);
    });

    test('comment beats label', () {
      expect(_fails('LO;OP: NOP'), "Unknown mnemonic: 'LO'");
    });

    test('label allows space before the colon', () {
      expect(assemble('LOOP : HLT\nJUN LOOP'), [0x01, 0x40, 0x00]);
    });

    test('space inside the prefix kills the label', () {
      expect(_fails('LO OP: HLT'), "Unknown mnemonic: 'LO'");
    });

    test('tab inside the prefix kills the label', () {
      expect(_fails('LO\tOP: HLT'), "Unknown mnemonic: 'LO'");
    });

    test('vertical tab is legal inside a label', () {
      const vt = '\u{b}';
      expect(
        assemble('LO${vt}OP: HLT\nJUN LO${vt}OP'),
        [0x01, 0x40, 0x00],
      );
    });

    test('form feed is legal inside a label', () {
      const ff = '\u{c}';
      expect(
        assemble('LO${ff}OP: HLT\nJUN LO${ff}OP'),
        [0x01, 0x40, 0x00],
      );
    });

    test('only the first colon splits', () {
      expect(_fails('A:B:C'), "Unknown mnemonic: 'B:C'");
    });

    test('empty prefix yields an empty ignored label', () {
      expect(assemble(': HLT'), [0x01]);
    });

    test('label-only line records the current counter', () {
      expect(assemble('HLT\nDONE:'), [0x01]);
      expect(assemble('DONE:\nHLT\nJUN DONE'), [0x01, 0x40, 0x00]);
      expect(assemble('HLT\nDONE:\nJUN DONE'), [0x01, 0x40, 0x01]);
    });

    test('mnemonics are case-insensitive', () {
      expect(assemble('hlt'), [0x01]);
      expect(assemble('nOp'), [0x00]);
      expect(assemble('fim P0, 16'), [0x20, 0x10]);
    });

    test('operands stay case-sensitive', () {
      expect(_fails('XCH r2'), "Invalid register: 'r2'");
    });

    test('tabs separate operands', () {
      expect(assemble('FIM\tP0,\t16'), [0x20, 0x10]);
    });

    test('empty comma segments filter out', () {
      expect(assemble('LDM 5,,,'), [0xD5]);
      expect(_fails('LDM ,,,'), 'LDM expects 1 operand(s), got 0');
    });

    test('space inside an operand reaches the symbol error', () {
      expect(_fails('JUN 1 2'), "Unknown symbol: '1 2'");
    });

    test('fullwidth colon is not a label colon', () {
      const fw = '\u{ff1a}';
      expect(
        _fails('LOOP${fw} HLT'),
        "Unknown mnemonic: 'LOOP${fw}'",
      );
    });

    test('all 25 rust whitespace scalars split and trim', () {
      const members = [
        0x09,
        0x0A,
        0x0B,
        0x0C,
        0x0D,
        0x20,
        0x85,
        0xA0,
        0x1680,
        0x2000,
        0x2001,
        0x2002,
        0x2003,
        0x2004,
        0x2005,
        0x2006,
        0x2007,
        0x2008,
        0x2009,
        0x200A,
        0x2028,
        0x2029,
        0x202F,
        0x205F,
        0x3000,
      ];
      expect(members, hasLength(25));
      for (final c in members) {
        final w = String.fromCharCode(c);
        if (c == 0x0A) {
          // U+000A ends the line itself, so the second half must be
          // a valid instruction of its own.
          expect(
            assemble('HLT${w}NOP'),
            [0x01, 0x00],
            reason: 'U+000a splits lines',
          );
        } else {
          expect(
            assemble('HLT${w}R1'),
            [0x01],
            reason: 'U+${c.toRadixString(16)} splits tokens',
          );
        }
        expect(
          assemble('${w}HLT$w'),
          [0x01],
          reason: 'U+${c.toRadixString(16)} trims',
        );
      }
    });

    test('near-whitespace scalars do not split', () {
      // 0x08/0x0E hug the C0 run, 0x86 hugs NEL, ZWSP and FEFF are
      // the classic impostors: each stays inside the mnemonic.
      for (final c in [0x08, 0x0E, 0x86, 0x200B, 0xFEFF]) {
        final w = String.fromCharCode(c);
        final message = _fails('HLT${w}R1');
        expect(message, startsWith('Unknown mnemonic: '));
        expect(message, contains(w));
      }
    });

    test('shrinking uppercase can stay on a boundary', () {
      // U+0131 folds to ASCII "I" (2 bytes to 1); here the slice
      // lands exactly on the next character: defined behavior.
      const dotless = '\u{131}';
      expect(
        _fails('${dotless}x R1'),
        "Unknown mnemonic: 'IX'",
      );
    });

    test('shrinking uppercase can split a character', () {
      // The same fold one byte later lands mid-character: the
      // reference panics, so the port throws StateError.
      const dotless = '\u{131}';
      expect(() => assemble('a${dotless} R1'), throwsStateError);
    });

    test('growing uppercase can overrun the line', () {
      // U+0149 expands to 3 bytes, past this 2-byte line: the
      // reference indexes out of bounds, so the port throws.
      const nPrecomposed = '\u{149}';
      expect(() => assemble(nPrecomposed), throwsStateError);
    });

    test('growing uppercase can stay in bounds', () {
      const nPrecomposed = '\u{149}';
      expect(
        _fails('${nPrecomposed} R1'),
        'Unknown mnemonic: \'\u{2bc}N\'',
      );
    });

    group('org', () {
      test('org zero-fills forward only', () {
        expect(assemble('ORG 5'), [0, 0, 0, 0, 0]);
        expect(assemble('HLT\nORG 5'), [0x01, 0, 0, 0, 0]);
        expect(assemble('ORG 5\nORG 2'), [0, 0, 0, 0, 0]);
        expect(assemble('ORG 0\nHLT'), [0x01]);
        final big = assemble('ORG 0x100\nHLT');
        expect(big, hasLength(257));
        expect(big.last, 0x01);
        expect(big.first, 0);
      });

      test('org reads only its first operand', () {
        expect(assemble('ORG 2, 99\nHLT'), [0, 0, 0x01]);
        expect(_fails('ORG'), 'ORG requires an operand');
        expect(_fails('ORG '), 'ORG requires an operand');
        expect(
          _fails('FOO: NOP\nORG FOO'),
          "Invalid number: 'FOO'",
        );
      });

      test('label on org records the pre-org counter', () {
        expect(
          assemble('LOOP: ORG 0x10\nHLT\nJUN LOOP'),
          [...List.filled(16, 0), 0x01, 0x40, 0x00],
        );
      });

      test('duplicate labels resolve to the last one', () {
        expect(assemble('X: NOP\nX: HLT\nJUN X'), [0x00, 0x01, 0x40, 0x01]);
      });
    });

    group('numbers', () {
      test('valid register forms', () {
        expect(assemble('XCH RR5'), [0xB5]);
        expect(assemble('XCH +5'), [0xB5]);
        expect(assemble('XCH R0'), [0xB0]);
        expect(assemble('XCH R007'), [0xB7]);
      });

      test('registers are not masked to four bits', () {
        expect(assemble('INC R16'), [0x70]);
        expect(assemble('INC R255'), [0xFF]);
        expect(assemble('LD R200'), [0xA0 | 200]);
      });

      test('invalid registers', () {
        for (final bad in ['R', 'r5', 'R256', 'R+', 'R5x', 'R 5', '+']) {
          expect(_fails('INC $bad'), "Invalid register: '$bad'");
        }
      });

      test('pairs wrap like release-mode u8 arithmetic', () {
        expect(assemble('SRC PP3'), [0x27]);
        expect(assemble('SRC P255'), [0xFF]);
        expect(assemble('FIN P255'), [0xFE]);
        expect(assemble('FIM P255, 0'), [0xFE, 0x00]);
      });

      test('invalid pairs', () {
        for (final bad in ['P', 'p0', 'P256', 'P+']) {
          expect(_fails('SRC $bad'), "Invalid register pair: '$bad'");
        }
      });

      test('number forms through org', () {
        expect(assemble('ORG +5\nHLT').length, 6);
        expect(assemble('ORG 007\nHLT').length, 8);
        expect(assemble('ORG 0xFF\nHLT').length, 256);
        expect(assemble('ORG 0xff\nHLT').length, 256);
        expect(assemble('ORG 0x+1F\nHLT').length, 32);
        expect(assemble('ORG 0000000000000000000005\nHLT').length, 6);
        for (final bad in [
          '0X1F',
          '0x',
          '+',
          '65536',
          '99999999999999999999',
          '0x12345',
          '0x+10000',
        ]) {
          expect(_fails('ORG $bad'), "Invalid number: '$bad'");
        }
      });

      test('resolve falls back from numbers to symbols', () {
        expect(_fails('LDM 0X1F'), "Unknown symbol: '0X1F'");
        expect(_fails('LDM 0x'), "Unknown symbol: '0x'");
        expect(_fails('LDM 65536'), "Unknown symbol: '65536'");
        expect(_fails('LDM +'), "Unknown symbol: '+'");
        expect(assemble('LDM 00000000000000007'), [0xD7]);
      });
    });

    group('symbols', () {
      test('numbers shadow number-like labels', () {
        expect(assemble('123: NOP\nJUN 123'), [0x00, 0x40, 0x7B]);
      });

      test('unknown symbol', () {
        expect(_fails('JUN NOPE'), "Unknown symbol: 'NOPE'");
      });

      test('labels are case-sensitive', () {
        expect(assemble('Loop: HLT\nJUN Loop'), [0x01, 0x40, 0x00]);
        expect(_fails('Loop: HLT\nJUN LOOP'), "Unknown symbol: 'LOOP'");
      });

      test('forward references resolve', () {
        expect(assemble('JUN DONE\nDONE: HLT'), [0x40, 0x02, 0x01]);
      });

      test('far symbols split across jun bytes', () {
        final binary = assemble('ORG 0x1FF\nX: NOP\nJUN X');
        expect(binary.sublist(0x1FF), [0x00, 0x41, 0xFF]);
      });

      test('huge counters truncate symbols to sixteen bits', () {
        final binary = assemble('${'NOP\n' * 66000}X:\nJUN X');
        expect(binary, hasLength(66002));
        expect(binary.sublist(66000), [0x41, 0xD0]);
      });
    });

    group('arity', () {
      test('operand-less mnemonics ignore operands', () {
        expect(assemble('NOP R1, R2'), [0x00]);
        expect(assemble('HLT R1'), [0x01]);
        expect(assemble('WRM R1'), [0xE0]);
        expect(assemble('CLC 1, 2, 3'), [0xF1]);
      });

      test('arity errors name the mnemonic and counts', () {
        expect(_fails('LDM'), 'LDM expects 1 operand(s), got 0');
        expect(_fails('LDM 1, 2'), 'LDM expects 1 operand(s), got 2');
        expect(_fails('FIM P0'), 'FIM expects 2 operand(s), got 1');
        expect(_fails('JCN 1'), 'JCN expects 2 operand(s), got 1');
        expect(_fails('JCN 1, 2, 3'), 'JCN expects 2 operand(s), got 3');
        expect(_fails('ISZ R1'), 'ISZ expects 2 operand(s), got 1');
        expect(_fails('ADD_IMM R1, R2'), 'ADD_IMM expects 3 operand(s), got 2');
        expect(_fails('JUN'), 'JUN expects 1 operand(s), got 0');
        expect(_fails('SRC'), 'SRC expects 1 operand(s), got 0');
      });
    });

    group('precedence', () {
      test('jcn checks the page before the condition', () {
        final cross = 'ORG 0\nJCN BAD, DONE\n${'NOP\n' * 300}DONE:\nHLT\n';
        expect(_fails(cross), contains('outside the page'));
        expect(_fails('JCN BAD'), 'JCN expects 2 operand(s), got 1');
      });

      test('isz resolves the address before the register', () {
        expect(
          _fails('ISZ BADREG, BADADDR'),
          "Unknown symbol: 'BADADDR'",
        );
        expect(
          _fails('ISZ BADREG, 5'),
          "Invalid register: 'BADREG'",
        );
      });

      test('add-imm parses the register before the immediate', () {
        expect(
          _fails('ADD_IMM X, BADREG, BADIMM'),
          "Invalid register: 'BADREG'",
        );
        expect(
          _fails('ADD_IMM X, R2, BADIMM'),
          "Unknown symbol: 'BADIMM'",
        );
        expect(assemble('ADD_IMM GARBAGE, R2, 5'), [0xD5, 0x82]);
      });

      test('fim parses the pair before the address', () {
        expect(
          _fails('FIM BADPAIR, BADADDR'),
          "Invalid register pair: 'BADPAIR'",
        );
      });

      test('pass one errors beat pass two errors', () {
        expect(_fails('BOGUS1\nBOGUS2'), "Unknown mnemonic: 'BOGUS1'");
        expect(
          _fails('LDM BADADDR\nBOGUS'),
          "Unknown mnemonic: 'BOGUS'",
        );
      });
    });

    group('encoding', () {
      test('immediates truncate to the low nibble', () {
        expect(assemble('LDM 0xAB'), [0xDB]);
        expect(assemble('LDM 0x1234'), [0xD4]);
        expect(assemble('BBL 0x1F'), [0xCF]);
      });

      test('jumps split the address across bytes', () {
        expect(assemble('JUN 0x1234'), [0x42, 0x34]);
        expect(assemble('JMS 0xABC'), [0x5A, 0xBC]);
      });

      test('jcn accepts its own page edge', () {
        final edge = assemble('ORG 0xFE\nJCN 1, 0x100');
        expect(edge, hasLength(256));
        expect(edge.sublist(254), [0x11, 0x00]);
      });

      test('jcn rejects the neighboring page edge', () {
        expect(
          _fails('ORG 0xFF\nJCN 1, 0xFF'),
          'JCN target 0x0ff is outside the page of the JCN at 0x0ff; '
          'JCN reaches only its own 256-byte page',
        );
      });

      test('jcn conditions accept label values', () {
        expect(
          assemble('C: NOP\nJCN C, DONE\nDONE: HLT'),
          [0x00, 0x10, 0x03, 0x01],
        );
      });

      test('formula goldens', () {
        expect(assemble('SRC P7'), [0x2F]);
        expect(assemble('FIN P7'), [0x3E]);
        expect(assemble('JIN P7'), [0x3F]);
        expect(assemble('FIM P3, 0xAB'), [0x26, 0xAB]);
        expect(assemble('ISZ R9, 0x1FF'), [0x79, 0xFF]);
        expect(assemble('ADD_IMM IGN, R4, 0x1C'), [0xDC, 0x84]);
      });

      test('every sized mnemonic encodes', () {
        final lines = [
          'ORG 0',
          'JCN 0, 2',
          'NOP',
          'HLT',
          'WRM',
          'LDM 0',
          'BBL 0',
          'INC R0',
          'ADD R0',
          'SUB R0',
          'LD R0',
          'XCH R0',
          'SRC P0',
          'FIN P0',
          'JIN P0',
          'FIM P0, 0',
          'JUN 0',
          'JMS 0',
          'ISZ R0, 0',
          'ADD_IMM X, R0, 0',
          'CLB',
          'CLC',
          'IAC',
          'CMC',
          'CMA',
          'RAL',
          'RAR',
          'TCC',
          'DAC',
          'TCS',
          'STC',
          'DAA',
          'KBP',
          'DCL',
        ];
        expect(assemble(lines.join('\n')), [
          0x10,
          0x02,
          0x00,
          0x01,
          0xE0,
          0xD0,
          0xC0,
          0x60,
          0x80,
          0x90,
          0xA0,
          0xB0,
          0x21,
          0x30,
          0x31,
          0x20,
          0x00,
          0x40,
          0x00,
          0x50,
          0x00,
          0x70,
          0x00,
          0xD0,
          0x80,
          0xF0,
          0xF1,
          0xF2,
          0xF3,
          0xF4,
          0xF5,
          0xF6,
          0xF7,
          0xF8,
          0xF9,
          0xFA,
          0xFB,
          0xFC,
          0xFD,
        ]);
      });

      test('empty programs assemble to nothing', () {
        expect(assemble(''), isEmpty);
        expect(assemble('  \n ; x \n'), isEmpty);
        expect(assemble('HLT'), [0x01]);
      });

      test('unknown mnemonics report uppercased', () {
        expect(_fails('BOGUS'), "Unknown mnemonic: 'BOGUS'");
        expect(_fails('bogus'), "Unknown mnemonic: 'BOGUS'");
      });

      test('all nine uppercase expansions agree', () {
        final cases = {
          0xDF: 'SS',
          0xFB00: 'FF',
          0xFB01: 'FI',
          0xFB02: 'FL',
          0xFB03: 'FFI',
          0xFB04: 'FFL',
          0xFB05: 'ST',
          0xFB06: 'ST',
        };
        cases.forEach((code, expansion) {
          final ch = String.fromCharCode(code);
          expect(_fails('${ch}0 R1'), "Unknown mnemonic: '${expansion}0'");
        });
        // U+0149 expands to U+02BC plus N (3 bytes, all probed).
        final kra = String.fromCharCode(0x149);
        final apos = String.fromCharCode(0x2BC);
        expect(_fails('${kra}0 R1'), "Unknown mnemonic: '${apos}N0'");
      });
    });
  });
}
