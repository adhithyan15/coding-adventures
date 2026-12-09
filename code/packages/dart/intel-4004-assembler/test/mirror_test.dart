/// Mirror tests for `coding_adventures_intel_4004_assembler`: the
/// four reference tests transcribed case-for-case (with full-output
/// assertions where the reference only checks a slice), plus
/// value/Debug mirrors for the error type.
library;

import 'package:coding_adventures_intel_4004_assembler/intel_4004_assembler.dart';
import 'package:test/test.dart';

/// Runs [source] through the assembler, returning the failure text.
/// Fails the test when assembly unexpectedly succeeds.
String _fails(String source) {
  try {
    assemble(source);
  } on AssemblerError catch (error) {
    return error.message;
  }
  fail('expected AssemblerError for ${_show(source)}');
}

String _show(String source) => source.replaceAll('\n', '\\n');

void main() {
  group('mirrors', () {
    test('jcn within its page assembles', () {
      final binary = assemble(
        'ORG 0x000\nJCN 0x4, DONE\nNOP\nDONE:\nHLT\n',
      );
      expect(binary.sublist(0, 2), [0x14, 0x03]);
      expect(binary, [0x14, 0x03, 0x00, 0x01]);
    });

    test('jcn to another page is rejected', () {
      // 300 NOPs push DONE onto page 1; JCN's one-byte target
      // cannot say so.
      final source = 'ORG 0x000\nJCN 0x4, DONE\n${'NOP\n' * 300}DONE:\nHLT\n';
      expect(_fails(source), contains('JCN'));
    });

    test('jcn page error text is exact', () {
      final source = 'ORG 0x000\nJCN 0x4, DONE\n${'NOP\n' * 300}DONE:\nHLT\n';
      expect(
        _fails(source),
        'JCN target 0x12e is outside the page of the JCN at 0x000; '
        'JCN reaches only its own 256-byte page',
      );
    });

    test('assembles simple program', () {
      final binary = assemble('ORG 0x000\nLDM 5\nXCH R2\nHLT\n');
      expect(binary, [0xD5, 0xB2, 0x01]);
    });

    test('assembles accumulator group', () {
      final binary = assemble(
        'ORG 0x000\nCLB\nCLC\nIAC\nCMC\nCMA\nRAL\nRAR\nTCC\nDAC\nTCS\n'
        'STC\nDAA\nKBP\nDCL\n',
      );
      expect(binary, [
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

    test('error toString is the raw message', () {
      const error = AssemblerError('ORG requires an operand');
      expect(error.toString(), 'ORG requires an operand');
    });

    test('error debugName mirrors Rust Debug', () {
      const error = AssemblerError(
        'Unknown symbol: \'a"b\\c\nd\xa0\u{e9}\r\t\x00\'',
      );
      expect(
        error.debugName,
        'AssemblerError("Unknown symbol: \'a\\"b\\\\c\\nd\\u{a0}\u{e9}'
        '\\r\\t\\0\'")',
      );
    });

    test('error has value semantics and throws as Exception', () {
      const a = AssemblerError('X');
      const b = AssemblerError('X');
      const c = AssemblerError('Y');
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == c, isFalse);
      expect(a == 'X', isFalse);
      expect(a, isA<Exception>());
      expect(() => assemble('BOGUS'), throwsA(isA<AssemblerError>()));
    });

    test('assembler value mirrors reference items', () {
      const assembler = Intel4004Assembler();
      expect(assembler.toString(), 'Intel4004Assembler');
      expect(assembler.assemble('HLT'), assemble('HLT'));
      expect(assemble('HLT'), [0x01]);
    });
  });
}
