/// Property tests for `coding_adventures_oct_semantic_tokens`,
/// using the in-lane `pbt` package: document order, mnemonic
/// stability, pre-tokenised equivalence, and determinism — all
/// with fixed seeds.
library;

import 'package:coding_adventures_oct_lexer/oct_lexer.dart';
import 'package:coding_adventures_oct_semantic_tokens/oct_semantic_tokens.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _fragments = [
  'fn ',
  'f',
  'main',
  'x',
  'abc123',
  'u8',
  'bool',
  'true',
  '42',
  '0xFF',
  '0b1010',
  'let ',
  '=',
  '==',
  '!=',
  '+',
  '&&',
  ' ',
  '\n',
  '(',
  ')',
  '{',
  '}',
  ',',
  ';',
  ':',
  '->',
  '<',
  'if',
  'in',
  'out',
  'carry',
  'loop',
  'return ',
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
          BigInt.from(8501),
          PbtOptions(numTests: 300, seed: BigInt.from(8501)),
          (rng) => gen.sample(rng),
          (picks) {
            String src;
            try {
              src = _source(picks);
              // The lexer may reject hostile soup; that failure
              // belongs to the dep lane, not this one.
              tokenizeOct(src);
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
          BigInt.from(8502),
          PbtOptions(numTests: 100, seed: BigInt.from(8502)),
          (rng) => gen.sample(rng),
          (k) {
            const expected = [
              'keyword',
              'macro',
              'boolean',
              'number',
              'type',
              'variable',
              'operator',
              'punctuation',
              'comment',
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
          BigInt.from(8503),
          PbtOptions(numTests: 300, seed: BigInt.from(8503)),
          (rng) => gen.sample(rng),
          (picks) {
            final src = _source(picks);
            List<SemanticToken> direct;
            try {
              direct = semanticTokens(src);
            } catch (_) {
              return true;
            }
            final viaStream = tokensFrom(tokenizeOct(src));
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
          BigInt.from(8504),
          PbtOptions(numTests: 300, seed: BigInt.from(8504)),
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
