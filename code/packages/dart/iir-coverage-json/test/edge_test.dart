/// Edge tests: escape arms and corners the mirrors do not reach.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:coding_adventures_iir_coverage_json/iir_coverage_json.dart';
import 'package:test/test.dart';

String _jsonForPath(String path) {
  final module = iir.IIRModule(name: 'test', language: 'test')
    ..functions.add(iir.IIRFunction(
      name: 'f',
      params: [],
      returnType: 'any',
      instructions: [
        iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
      ],
      sourceMap: [iir.SourceLoc(1, 1)],
    ));
  final report = buildReport(
      module,
      {
        'f': {0}
      },
      path);
  return toJson(report);
}

void main() {
  group('escape edges', () {
    test('every C0 control escapes or passes correctly', () {
      // Control chars built from code points (no escape-sequence
      // transit involved): short forms for \b \t \n \f \r, \u00xx
      // for the rest, and no literal control byte in the output.
      final short = {8: r'\b', 9: r'\t', 10: r'\n', 12: r'\f', 13: r'\r'};
      for (var c = 0; c < 0x20; c++) {
        final path = 'p${String.fromCharCode(c)}q';
        final json = _jsonForPath(path);
        expect(json.contains(String.fromCharCode(c)), isFalse,
            reason: 'raw U+${c.toRadixString(16)} leaked');
        final want = short[c] ?? '\\u${c.toRadixString(16).padLeft(4, '0')}';
        expect(json, contains('"path":"p${want}q"'),
            reason: 'U+${c.toRadixString(16)}');
      }
    });

    test('DEL passes through like any printable', () {
      // Rust's {:?}-style guard is `< 0x20`; DEL (0x7F) is not
      // escaped by either side.
      final json = _jsonForPath('a${String.fromCharCode(0x7F)}b');
      expect(json, contains('"path":"a${String.fromCharCode(0x7F)}b"'));
    });

    test('empty path renders as empty string', () {
      expect(_jsonForPath(''), contains('"path":""'));
    });

    test('exact document with multi-hit lines', () {
      final module = iir.IIRModule(name: 'test', language: 'test')
        ..functions.add(iir.IIRFunction(
          name: 'f',
          params: [],
          returnType: 'any',
          instructions: [
            iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
            iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
            iir.IIRInstr(op: 'nop', srcs: [], typeHint: 'any'),
          ],
          sourceMap: [
            iir.SourceLoc(9, 1),
            iir.SourceLoc(9, 2),
            iir.SourceLoc(4, 1),
          ],
        ));
      final report = buildReport(
          module,
          {
            'f': {0, 1, 2}
          },
          'm.twig');
      expect(
          toJson(report),
          equals('{"schema_version":1,"files":[{"path":"m.twig",'
              '"lines_found":2,"lines_hit":2,"lines":['
              '{"line":4,"iir_hit_count":1},'
              '{"line":9,"iir_hit_count":2}]}]}'));
    });
  });
}
