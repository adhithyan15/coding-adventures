/// Mirrors of the reference `abi` tests.
///
/// `dynSymbol` takes a [String] (UTF-16 validity is established by
/// the caller holding one), so the invalid-UTF-8 panic arm has no
/// Dart expression; everything else ports directly.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

void main() {
  group('abi', () {
    test('dyn pair new round trip', () {
      final v = dynPairNew(
        LispyValue.fromInt(1).bits,
        LispyValue.fromInt(2).bits,
      );
      final pair = LispyValue.fromRawBits(v);
      expect(pair.isHeap(), isTrue);
      expect(dynPairFirst(v), equals(LispyValue.fromInt(1).bits));
      expect(dynPairRest(v), equals(LispyValue.fromInt(2).bits));
    });

    test('not a pair names the tag and never the word', () {
      // The reference catches the panic; the port asserts the
      // exact refusal text plus the word-absence rule per row.
      const closureLikeWord = 0x7f1234567890 | 7;
      final rows = [
        (
          LispyValue.fromInt(5).bits,
          'dyn_pair_first: argument with tag 0 (int) is not a pair'
        ),
        (
          LispyValue.nil.bits,
          'dyn_pair_first: argument with tag 1 (nil) is not a pair'
        ),
        (
          LispyValue.falseValue.bits,
          'dyn_pair_first: argument with tag 3 (#f) is not a pair'
        ),
        (
          LispyValue.trueValue.bits,
          'dyn_pair_first: argument with tag 5 (#t) is not a pair'
        ),
        (
          closureLikeWord,
          'dyn_pair_first: argument with tag 7 (heap object) is not a pair'
        ),
        (
          LispyValue.symbol(const SymbolId(1)).bits,
          'dyn_pair_first: argument with tag 2 (symbol) is not a pair'
        ),
        (4, 'dyn_pair_first: argument with tag 4 (unused tag) is not a pair'),
        (6, 'dyn_pair_first: argument with tag 6 (unused tag) is not a pair'),
      ];
      for (final (word, want) in rows) {
        final msg = notAPairMessage('dyn_pair_first', word);
        expect(msg, equals(want));
        expect(msg.contains('0x'), isFalse,
            reason: 'the word must not be printed: $msg');
      }
      // And the readers refuse with that text.
      expect(
          () => dynPairFirst(LispyValue.fromInt(5).bits),
          throwsA(predicate((e) =>
              e is StateError &&
              '$e'.contains(
                  'dyn_pair_first: argument with tag 0 (int) is not a pair'))));
    });

    test('dyn symbol interns', () {
      final v = dynSymbol('abi_symbol_test');
      final val = LispyValue.fromRawBits(v);
      expect(val.isSymbol(), isTrue);
      final v2 = dynSymbol('abi_symbol_test');
      expect(v, equals(v2));
    });

    test('dyn symbol handles empty string', () {
      final v = dynSymbol('');
      final val = LispyValue.fromRawBits(v);
      expect(val.isSymbol(), isTrue);
      expect(val.asSymbol(), equals(SymbolId.empty));
    });

    test('dyn make closure records captures', () {
      final v = dynMakeClosure(7, [
        LispyValue.fromInt(1).bits,
        LispyValue.fromInt(2).bits,
      ]);
      expect(dynClosureCaptureCount(v), equals(2));
      final clos = asClosure(LispyValue.fromRawBits(v))!;
      expect(clos.fnName, equals(const SymbolId(7)));
    });

    test('dyn make closure with zero captures', () {
      final v = dynMakeClosure(3, []);
      expect(dynClosureCaptureCount(v), equals(0));
    });
  });
}
