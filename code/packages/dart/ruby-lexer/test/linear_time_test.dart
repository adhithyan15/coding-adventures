/// #18814 — timing regressions: every fusion pass is linear.
///
/// Mirrors `linear_time_tests.rs`. Each input is built by lexing ONE
/// occurrence up to the end of the state machine and repeating that
/// token stream 200,000 times, one line per copy — then the 3.3 fusion
/// pipeline must finish well inside a generous bound.
library;

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';
import 'package:test/test.dart';

import 'test_support.dart';

/// Occurrences of each construct.
const int copies = 200000;

/// Generous on purpose. The linear passes need seconds for 200,000
/// occurrences; the quadratic ones needed minutes.
const Duration bound = Duration(seconds: 20);

/// The pre-fusion stream of [unit] (one line, ending in `\n`)
/// repeated [n] times, one line per copy, then the `Eof`.
(List<Token>, List<bool>) repeatedPrefusion(String unit, int n) {
  assert(unit.endsWith('\n') && '\n'.allMatches(unit).length == 1,
      '"$unit" must be one line');
  final pre = prefusion(unit)!;
  final toks = List<Token>.of(pre.$1);
  final ws = List<bool>.of(pre.$2);
  final eof = toks.removeLast();
  final eofWs = ws.removeLast();
  assert(eof.type == TokenType.eof);
  assert(toks.length == ws.length,
      '"$unit": tokens and whitespace flags out of step');
  final outToks = <Token>[];
  final outWs = <bool>[];
  for (var k = 0; k < n; k++) {
    for (var j = 0; j < toks.length; j++) {
      final t = toks[j];
      outToks.add(Token(
          type: t.type,
          value: t.value,
          line: t.line + k,
          column: t.column,
          flags: t.flags,
          typeName: t.typeName));
      outWs.add(ws[j]);
    }
  }
  outToks.add(Token(
      type: eof.type,
      value: eof.value,
      line: eof.line + n - 1,
      column: eof.column,
      flags: eof.flags,
      typeName: eof.typeName));
  outWs.add(eofWs);
  return (outToks, outWs);
}

void main() {
  /// Run the 3.3 fusion pipeline on [copies] occurrences of [unit],
  /// check it stays within [bound], and check every occurrence fused
  /// into [fused].
  void assertLinear(String unit, String fused) {
    final pre = repeatedPrefusion(unit, copies);
    final lexer = RubyLexer('3.3');
    lexer.tokens = pre.$1;
    lexer.whitespaceBeforeToken = pre.$2;
    final watch = Stopwatch()..start();
    lexer.runEraTokenFusions((_, __) {});
    watch.stop();
    // ignore: avoid_print
    print('#18814 "$unit" x $copies: fusion pipeline took ${watch.elapsed}');
    expect(watch.elapsed, lessThan(bound),
        reason:
            '#18814: fusing $copies x "$unit" took ${watch.elapsed} (bound $bound); a pass has gone quadratic again');
    final count = lexer.tokens.where((t) => t.value == fused).length;
    expect(count, equals(copies),
        reason: '"$unit": expected $copies fused "$fused" tokens');
  }

  group('linear-time fusion passes', () {
    test('safe nav fusion is linear', () => assertLinear('a&.b\n', '&.'));
    test('rational suffix fusion is linear',
        () => assertLinear('x = 2r\n', '2r'));
    test('imaginary suffix fusion is linear',
        () => assertLinear('x = 3i\n', '3i'));
    test('radix integer fusion is linear',
        () => assertLinear('x = 0x1F\n', '0x1F'));
    test('float fusion is linear', () => assertLinear('x = 1.5\n', '1.5'));
    test('unsigned exponent fusion is linear',
        () => assertLinear('x = 1e10\n', '1e10'));
    test('signed exponent fusion is linear',
        () => assertLinear('x = 1.5e-3\n', '1.5e-3'));
    test('inclusive range fusion is linear',
        () => assertLinear('r = 1..2\n', '..'));
    test('exclusive range fusion is linear',
        () => assertLinear('r = 1...2\n', '...'));
    test('right shift fusion is linear',
        () => assertLinear('x = a >> b\n', '>>'));
    test('right shift assign fusion is linear',
        () => assertLinear('a >>= b\n', '>>='));
    test('compound assign fusion is linear',
        () => assertLinear('a += 1\n', '+='));
    test('logical compound assign fusion is linear',
        () => assertLinear('a ||= 1\n', '||='));
    test('lambda arrow fusion is linear',
        () => assertLinear('f = ->(x) { x }\n', '->'));

    test('repeated stream matches lexing the repeated source', () {
      for (final unit in [
        'a&.b\n',
        'x = 2r\n',
        'x = 3i\n',
        'x = 0x1F\n',
        'x = 1.5\n',
        'x = 1e10\n',
        'x = 1.5e-3\n',
        'r = 1..2\n',
        'r = 1...2\n',
        'x = a >> b\n',
        'a >>= b\n',
        'a += 1\n',
        'a ||= 1\n',
        'f = ->(x) { x }\n',
      ]) {
        final a = repeatedPrefusion(unit, 4);
        final b = prefusion(unit * 4)!;
        expect(a.$1, equals(b.$1), reason: '"$unit" tokens');
        expect(a.$2, equals(b.$2), reason: '"$unit" flags');
      }
    });

    test('many heredocs on one line lex in linear time', () {
      const heredocs = 150000;
      final source = 'foo(${'<<A,' * heredocs}1)\n${'A\n' * heredocs}';
      expect(source.length, lessThanOrEqualTo(maxSourceBytes));
      final lexer = RubyLexer('3.3');
      final watch = Stopwatch()..start();
      lexer.push(source);
      lexer.finish();
      final tokens = lexer.drainTokens();
      watch.stop();
      // ignore: avoid_print
      print('#18814 $heredocs heredocs on one line: took ${watch.elapsed}');
      expect(watch.elapsed, lessThan(bound),
          reason:
              '#18814: $heredocs heredocs took ${watch.elapsed} (bound $bound)');
      final count = tokens
          .where((t) => t.type == TokenType.string && t.value == '<<A\nA')
          .length;
      expect(count, equals(heredocs));
      expect(tokens.any((t) => t.type == TokenType.name && t.value == 'A'),
          isFalse,
          reason: 'a tag survived');
    }, timeout: const Timeout(Duration(minutes: 5)));

    test('long heredoc tag over many lines lexes in linear time', () {
      const tagLen = 200000;
      const lines = 400000;
      final tag = 'T' * tagLen;
      final source = 'x = <<$tag\n${'\n' * lines}$tag\n';
      expect(source.length, lessThanOrEqualTo(maxSourceBytes));
      final lexer = RubyLexer('3.3');
      final watch = Stopwatch()..start();
      lexer.push(source);
      lexer.finish();
      final tokens = lexer.drainTokens();
      watch.stop();
      // ignore: avoid_print
      print('#18814 $tagLen-byte tag over $lines lines: took ${watch.elapsed}');
      expect(watch.elapsed, lessThan(bound),
          reason: '#18814: long heredoc tag took ${watch.elapsed} '
              '(bound $bound)');
      expect(
          tokens.any(
              (t) => t.type == TokenType.string && t.value.startsWith('<<T')),
          isTrue);
    }, timeout: const Timeout(Duration(minutes: 5)));
  });
}
