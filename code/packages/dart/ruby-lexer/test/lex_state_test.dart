/// Mirrors of the reference `lex_state.rs` unit tests.
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

void main() {
  group('lex-state', () {
    test('slash classification is total for non-arg states', () {
      for (final state in [
        LexState.exprBeg,
        LexState.exprMid,
        LexState.exprEnd,
        LexState.exprFname,
        LexState.exprDot,
      ]) {
        final r = state.slashIsRegex;
        final d = state.slashIsDivision;
        final o = state.needsOracleForSlash;
        final count = (r ? 1 : 0) + (d ? 1 : 0) + (o ? 1 : 0);
        expect(count, lessThanOrEqualTo(1),
            reason: 'state $state has conflicting slash classifications');
      }
    });

    test('arg needs oracle', () {
      expect(LexState.exprArg.needsOracleForSlash, isTrue);
      expect(LexState.exprArg.slashIsRegex, isFalse);
      expect(LexState.exprArg.slashIsDivision, isFalse);
    });

    test('default is expr beg', () {
      expect(LexState.initial, equals(LexState.exprBeg));
    });
  });
}
