/// Mirrors of the reference `errors` tests.
library;

import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:test/test.dart';

void main() {
  group('errors', () {
    test('error kind display', () {
      expect(ErrorKind.InvalidType.toString(), equals('InvalidType'));
      expect(ErrorKind.TypeMismatch.toString(), equals('TypeMismatch'));
      expect(ErrorKind.ConditionNotBool.toString(), equals('ConditionNotBool'));
    });

    test('error kind ordering', () {
      // InvalidType is more severe than ConditionNotBool.
      expect(ErrorKind.InvalidType < ErrorKind.ConditionNotBool, isTrue);
    });

    test('type check error display', () {
      final e = TypeCheckError(
        fnName: 'main',
        instrIdx: 3,
        kind: ErrorKind.TypeMismatch,
        message: "add: 'u8' vs 'f64'",
      );
      final s = e.toString();
      expect(s, contains('TypeMismatch'));
      expect(s, contains('main'));
      expect(s, contains('3'));
    });

    test('type check warning display', () {
      final w = TypeCheckWarning(
        fnName: 'loop_body',
        instrIdx: 7,
        message: 'unresolved',
      );
      final s = w.toString();
      expect(s, contains('warn'));
      expect(s, contains('loop_body'));
      expect(s, contains('7'));
    });
  });
}
