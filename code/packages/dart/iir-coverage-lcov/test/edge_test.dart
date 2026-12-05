/// Edge tests: sanitiser corners the mirrors do not reach.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:coding_adventures_iir_coverage_lcov/iir_coverage_lcov.dart';
import 'package:test/test.dart';

String _lcovForPath(String path) {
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
  return toLcov(report);
}

void main() {
  group('sanitiser edges', () {
    test('adjacent double token disarmed without rescanning', () {
      // replaceAll is single-pass: each occurrence gains one `_`,
      // and replacements are not rescanned.
      final lcov = _lcovForPath('end_of_recordend_of_record');
      expect(lcov, contains('SF:end_of_record_end_of_record_\n'));
    });

    test('pre-suffixed token gains one more underscore', () {
      final lcov = _lcovForPath('end_of_record_');
      expect(lcov, contains('SF:end_of_record__\n'));
    });

    test('crlf pair becomes two underscores', () {
      final lcov = _lcovForPath('a\r\nb');
      expect(lcov, contains('SF:a__b\n'));
      expect(lcov.contains('\r'), isFalse);
    });

    test('tab passes through unsanitised', () {
      // Only \r, \n, and the token are sanitised; tabs survive.
      final lcov = _lcovForPath('a\tb');
      expect(lcov, contains('SF:a\tb\n'));
    });

    test('empty path renders bare', () {
      expect(_lcovForPath(''), contains('SF:\n'));
    });

    test('exact multi-line document', () {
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
          toLcov(report),
          equals('TN:\n'
              'SF:m.twig\n'
              'DA:4,1\n'
              'DA:9,2\n'
              'LF:2\n'
              'LH:2\n'
              'end_of_record\n'));
    });
  });
}
