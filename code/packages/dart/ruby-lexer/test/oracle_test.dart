/// Mirrors of the reference `oracle.rs` unit tests.
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

void main() {
  group('oracle', () {
    test('no locals says no to everything', () {
      const oracle = NoLocals();
      expect(oracle.isLocal('foo'), isFalse);
      expect(oracle.isLocal('x'), isFalse);
      expect(oracle.inDef(), isFalse);
      expect(oracle.inBlock(), isFalse);
      expect(oracle.inLambda(), isFalse);
      expect(oracle.inClassBody(), isFalse);
    });

    test('static locals round trips', () {
      final oracle = StaticLocals.withLocals(['x', 'y', 'total']);
      expect(oracle.isLocal('x'), isTrue);
      expect(oracle.isLocal('y'), isTrue);
      expect(oracle.isLocal('total'), isTrue);
      expect(oracle.isLocal('foo'), isFalse);
    });

    test('static locals insert after construction', () {
      final oracle = StaticLocals();
      oracle.insert('counter');
      expect(oracle.isLocal('counter'), isTrue);
      expect(oracle.isLocal('other'), isFalse);
    });
  });
}
