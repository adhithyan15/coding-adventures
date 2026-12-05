/// Mirrors of the reference `source_loc` tests (8 tests).
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

void main() {
  group('source loc', () {
    test('new clamps oversize values', () {
      final loc = SourceLoc(0xFFFFFFFF + 100, 0x1FFFFFFFF);
      expect(loc.line, equals(0xFFFFFFFF));
      expect(loc.column, equals(0xFFFFFFFF));
    });

    test('new passes through normal values', () {
      final loc = SourceLoc(42, 7);
      expect(loc.line, equals(42));
      expect(loc.column, equals(7));
    });

    test('synthetic sentinel is zero zero', () {
      expect(SourceLoc.synthetic.line, equals(0));
      expect(SourceLoc.synthetic.column, equals(0));
      expect(SourceLoc.synthetic.isSynthetic(), isTrue);
    });

    test('non synthetic loc reports not synthetic', () {
      final loc = SourceLoc(1, 1);
      expect(loc.isSynthetic(), isFalse);
    });

    test('line only zero is still synthetic only when column also zero', () {
      final loc = SourceLoc(0, 5);
      expect(loc.isSynthetic(), isFalse);
    });

    test('display formats normal loc', () {
      final loc = SourceLoc(3, 14);
      expect('$loc', equals('3:14'));
    });

    test('display formats synthetic loc', () {
      expect('${SourceLoc.synthetic}', equals('<synthetic>'));
    });

    test('copy clone eq hash derived', () {
      final a = SourceLoc(1, 1);
      final b = a;
      expect(a, equals(b));
      final set = <SourceLoc>{};
      set.add(a);
      expect(set.contains(b), isTrue);
    });
  });
}
