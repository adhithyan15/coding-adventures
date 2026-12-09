/// Property tests for `coding_adventures_basic_semantic_tokens`,
/// using the in-lane `pbt` package: document order, mnemonic
/// stability, pre-tokenised equivalence, and determinism — all
/// with fixed seeds.
library;

import 'package:coding_adventures_basic_semantic_tokens/basic_semantic_tokens.dart';
import 'package:coding_adventures_dartmouth_basic_lexer/dartmouth_basic_lexer.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _fragments = [
  '10 ',
  '20 ',
  'LET ',
  'PRINT ',
  'A',
  'B7',
  'X0',
  '42',
  '3.14',
  '"S"',
  'SIN',
  'FNA',
  '=',
  '<=',
  '<>',
  '+',
  ' ',
  '\n',
  '(',
  ')',
  ',',
  ';',
  'IF ',
  'THEN ',
  'GOTO ',
  'END',
];

String _source(List<BigInt> picks) =>
    [for (final p in picks) _fragments[p.toInt() % _fragments.length]].join();

void main() {
  group('properties', () {
    test('tokens_come_out_in_document_order', () {
      final gen = Gen.list(1, 24, Gen.integer(BigInt.zero, BigInt.from(1000)));
      _check(
        'order',
        checkProperty<List<BigInt>>(
          BigInt.from(8601),
          PbtOptions(numTests: 300, seed: BigInt.from(8601)),
          (rng) => gen.sample(rng),
          (picks) {
            String src;
            try {
              src = _source(picks);
              // The lexer may reject hostile soup; that failure
              // belongs to the dep lane, not this one.
              tokenizeDartmouthBasic(src);
            } catch (_) {
              return true;
            }
            final toks = semanticTokens(src);
            var lastLine = 0;
            var lastCol = 0;
            for (final t in toks) {
              if (t.line < lastLine ||
                  (t.line == lastLine && t.column < lastCol)) {
                return false;
              }
              lastLine = t.line;
              lastCol = t.column;
            }
            return true;
          },
        ),
      );
    });

    test('mnemonics_are_stable', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(8));
      _check(
        'mnemonic',
        checkProperty<BigInt>(
          BigInt.from(8602),
          PbtOptions(numTests: 100, seed: BigInt.from(8602)),
          (rng) => gen.sample(rng),
          (k) {
            const expected = [
              'label',
              'keyword',
              'number',
              'string',
              'variable',
              'function',
              'function',
              'operator',
              'punctuation',
            ];
            final kind = TokenKind.values[k.toInt()];
            return kind.mnemonic == expected[k.toInt()] &&
                kind.toString() == expected[k.toInt()];
          },
        ),
      );
    });

    test('pre_tokenised_input_matches_direct', () {
      final gen = Gen.list(1, 24, Gen.integer(BigInt.zero, BigInt.from(1000)));
      _check(
        'equivalence',
        checkProperty<List<BigInt>>(
          BigInt.from(8603),
          PbtOptions(numTests: 300, seed: BigInt.from(8603)),
          (rng) => gen.sample(rng),
          (picks) {
            final src = _source(picks);
            List<SemanticToken> direct;
            try {
              direct = semanticTokens(src);
            } catch (_) {
              return true;
            }
            final viaStream = tokensFrom(tokenizeDartmouthBasic(src));
            if (direct.length != viaStream.length) {
              return false;
            }
            for (var i = 0; i < direct.length; i++) {
              if (direct[i] != viaStream[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('extraction_is_deterministic', () {
      final gen = Gen.list(1, 24, Gen.integer(BigInt.zero, BigInt.from(1000)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(8604),
          PbtOptions(numTests: 300, seed: BigInt.from(8604)),
          (rng) => gen.sample(rng),
          (picks) {
            final src = _source(picks);
            String run() {
              try {
                return '${semanticTokens(src)}';
              } catch (e) {
                return 'ERR ${e.runtimeType}';
              }
            }

            return run() == run();
          },
        ),
      );
    });
  });
}
