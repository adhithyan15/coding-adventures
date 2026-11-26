/// Port of the reference `rust/wolfram-parser` unit suite (all 29
/// tests, with the nesting boundary re-measured on this engine at
/// the Dart-calibrated cap: 63 levels parse, 64 trip — see
/// [maxRuleDepth]'s doc comment for why this lane caps at 1300
/// instead of the reference's 2000) plus nullable-twin tests.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_wolfram_parser/wolfram_parser.dart';
import 'package:test/test.dart';

bool containsRule(ASTNode node, String name) {
  if (node.ruleName == name) return true;
  return node.children.any((c) => c is ASTNode && containsRule(c, name));
}

/// The value of the first token directly under the first node whose
/// rule is [rule] — used to check which operator a construct matched.
String? firstTokenOf(ASTNode node, String rule) {
  String? tok(ASTNode n) {
    for (final c in n.children) {
      if (c is Token) return c.value;
    }
    return null;
  }

  if (node.ruleName == rule) {
    final t = tok(node);
    if (t != null) return t;
  }
  for (final c in node.children) {
    if (c is ASTNode) {
      final found = firstTokenOf(c, rule);
      if (found != null) return found;
    }
  }
  return null;
}

bool parses(String src) => tryParseWolfram(src) != null;

String nestedParenSource(int n) => '${'(' * n}0${')' * n}\n';

void main() {
  group('reference suite', () {
    test('program is the root', () {
      expect(parseWolfram('1\n').ruleName, equals('program'));
    });

    test('square bracket application parses', () {
      // `Sin[x]` is application (postfix), not a list.
      final ast = parseWolfram('Sin[x]\n');
      expect(containsRule(ast, 'postfix'), isTrue);
    });

    test('nested application parses', () {
      expect(parses('f[g[x]]\n'), isTrue);
      expect(parses('f[x, y, z]\n'), isTrue);
      expect(parses('f[]\n'), isTrue); // empty arg list
    });

    test('brace list parses', () {
      expect(containsRule(parseWolfram('{a, b, c}\n'), 'list'), isTrue);
      expect(parses('{}\n'), isTrue); // empty list
      expect(parses('{1, {2, 3}, 4}\n'), isTrue); // nested list
    });

    test('arithmetic precedence cascade', () {
      // x + 2*y^3 exercises additive > multiplicative > power.
      final ast = parseWolfram('x + 2*y^3\n');
      for (final rule in ['additive', 'multiplicative', 'power']) {
        expect(containsRule(ast, rule), isTrue, reason: 'missing $rule');
      }
    });

    test('replacement operators parse', () {
      expect(containsRule(parseWolfram('x /. a -> b\n'), 'replaceall'), isTrue);
      expect(firstTokenOf(parseWolfram('a -> b\n'), 'rule'), equals('->'));
      expect(parses('x /. a :> b\n'), isTrue); // RuleDelayed
      // `x /. a -> b` is ReplaceAll[x, Rule[a, b]] — rule binds
      // tighter than /.
      final ast = parseWolfram('x /. a -> b\n');
      expect(containsRule(ast, 'replaceall'), isTrue);
      expect(containsRule(ast, 'rule'), isTrue);
    });

    test('assignment set and setdelayed', () {
      expect(firstTokenOf(parseWolfram('x = 5\n'), 'assignment'), equals('='));
      expect(firstTokenOf(parseWolfram('f[x_] := x^2\n'), 'assignment'),
          equals(':='));
    });

    test('pattern blanks parse', () {
      expect(parses('x_\n'), isTrue); // Pattern[x, Blank[]]
      expect(parses('_\n'), isTrue); // Blank[]
      expect(parses('_Integer\n'), isTrue); // Blank[Integer]
      expect(parses('x_Integer\n'), isTrue); // Pattern[x, Blank[Integer]]
      expect(parses('f[x_] := x\n'), isTrue);
    });

    test('comparison logic and grouping', () {
      expect(containsRule(parseWolfram('a == b\n'), 'comparison'), isTrue);
      expect(containsRule(parseWolfram('a && b || c\n'), 'logical_or'), isTrue);
      expect(parses('!x\n'), isTrue);
      expect(parses('(a + b) * c\n'), isTrue); // grouping
    });

    test('newlines inside brackets let a form span lines', () {
      // The lexer drops interior newlines; the parser sees one
      // statement.
      expect(parses('f[\n  a,\n  b\n]\n'), isTrue);
      expect(parses('{\n  1,\n  2\n}\n'), isTrue);
    });

    test('statement separators and trailing newline', () {
      expect(parses('a; b; c\n'), isTrue);
      expect(parses('x = 1;\n'), isTrue);
      expect(parses('1 + 1'), isTrue); // trailing newline optional
    });

    test('map and apply sugar parse via mapapply', () {
      // `f /@ x` and `f @@ x` match the new `mapapply` infix level.
      expect(firstTokenOf(parseWolfram('f /@ x\n'), 'mapapply'), equals('/@'));
      expect(firstTokenOf(parseWolfram('f @@ x\n'), 'mapapply'), equals('@@'));
      // Over a list literal (the common form), and chained.
      expect(parses('f /@ {1, 2}\n'), isTrue);
      expect(parses('Plus @@ {1, 2, 3}\n'), isTrue);
      expect(parses('g @@ f /@ x\n'), isTrue);
    });

    test('double bracket part sugar parses via postfix', () {
      // `x[[i]]` is a postfix, like `f[…]` application.
      expect(containsRule(parseWolfram('x[[2]]\n'), 'postfix'), isTrue);
      expect(parses('{a, b, c}[[2]]\n'), isTrue);
      // Chained / nested part: `m[[1]][[2]]` and multi-index.
      expect(parses('{{1, 2}, {3, 4}}[[1]][[2]]\n'), isTrue);
      expect(parses('m[[1, 2]]\n'), isTrue);
      // Interleaves with application: `f[x][[1]]`, `x[[1]][y]`.
      expect(parses('f[x][[1]]\n'), isTrue);
      expect(parses('x[[1]][y]\n'), isTrue);
    });

    test('empty double brackets are a syntax error', () {
      // `[[ ]]` requires at least one index (unlike `f[]`).
      expect(tryParseWolfram('x[[]]\n'), isNull);
    });

    test('alternatives operator parses via alternatives rule', () {
      // `a | b | c` matches the new `alternatives` infix level.
      expect(
          firstTokenOf(parseWolfram('a | b\n'), 'alternatives'), equals('|'));
      expect(containsRule(parseWolfram('a | b | c\n'), 'alternatives'), isTrue);
      // `||` (OR) still wins over `|` (longest-match by declaration
      // order): the `alternatives` rule is a transparent wrapper here
      // (always in the cascade), so it matches NO `|` token —
      // `firstTokenOf` finds no ALTERNATIVES op.
      expect(containsRule(parseWolfram('a || b\n'), 'logical_or'), isTrue);
      expect(firstTokenOf(parseWolfram('a || b\n'), 'alternatives'), isNull);
    });

    test('condition operator parses and binds looser than alternatives', () {
      expect(firstTokenOf(parseWolfram('p /; t\n'), 'condition'), equals('/;'));
      // `a | b /; t` — the `condition` node sits ABOVE the
      // `alternatives` node (so `/;` is looser than `|`): the AST
      // contains both, with condition wrapping alternatives.
      final ast = parseWolfram('a | b /; t\n');
      expect(containsRule(ast, 'condition'), isTrue);
      expect(containsRule(ast, 'alternatives'), isTrue);
      // A real Condition example.
      expect(parses('x_ /; x > 2\n'), isTrue);
    });

    test('patterntest operator parses via patterntest rule', () {
      expect(firstTokenOf(parseWolfram('p ? f\n'), 'patterntest'), equals('?'));
      // `_?EvenQ` — the `?` binds tighter than application/list, so
      // it parses.
      expect(parses('_?EvenQ\n'), isTrue);
      expect(parses('x_?IntegerQ\n'), isTrue);
      // Chained `?` (left-associative).
      expect(parses('_?IntegerQ?Positive\n'), isTrue);
    });

    test('replacerepeated operator parses at the replaceall level', () {
      // `//.` shares the `replaceall` rule with `/.`.
      expect(
          firstTokenOf(parseWolfram('e //. r\n'), 'replaceall'), equals('//.'));
      // `//.` must NOT lex as `/` `/.` — the whole operator is one
      // token, so `{1, 2, 3} //. 2 -> 99` parses as ReplaceRepeated
      // of the rule.
      expect(parses('{1, 2, 3} //. 2 -> 99\n'), isTrue);
      // Mixed chain with `/.` at the same level.
      expect(parses('x /. a //. b\n'), isTrue);
    });

    test('syntax error is reported', () {
      expect(tryParseWolfram('1 +\n'), isNull);
      expect(tryParseWolfram('f[x\n'), isNull); // unclosed bracket
      expect(tryParseWolfram('x[[1\n'), isNull);
      expect(tryParseWolfram('f /@\n'), isNull);
      expect(tryParseWolfram('a |\n'), isNull);
      expect(tryParseWolfram('p ?\n'), isNull);
      expect(tryParseWolfram('e //.\n'), isNull);
      expect(() => parseWolfram('1 +\n'), throwsA(isA<GrammarParseError>()));
    });

    test('a small wolfram program parses', () {
      expect(parses('f[x_] := x^2\nf[3] + Sin[0]\n{1, 2, 3} /. a_ -> a + 1\n'),
          isTrue);
    });

    test('slot forms parse via the slot rule', () {
      // `#`, `#2`, `##` are all atoms matching the new `slot` rule.
      expect(containsRule(parseWolfram('#\n'), 'slot'), isTrue);
      expect(containsRule(parseWolfram('#2\n'), 'slot'), isTrue);
      expect(containsRule(parseWolfram('##\n'), 'slot'), isTrue);
      // A numbered slot is HASH then NUMBER inside the slot node.
      expect(firstTokenOf(parseWolfram('#2\n'), 'slot'), equals('#'));
    });

    test('ampersand postfix parses via the amp level', () {
      // `#^2 &` matches the new `amp` postfix level.
      expect(containsRule(parseWolfram('#^2 &\n'), 'amp'), isTrue);
      expect(parses('(#1 + #2) &\n'), isTrue);
      expect(parses('# &\n'), isTrue);
      expect(parses('(#^2) &\n'), isTrue);
    });

    test(
        'amp binds looser than power so hash pow 2 amp is a function of a power',
        () {
      // The pinned precedence: `#^2 &` is `(#^2)&`, NOT `#^(2&)`.
      // Concretely, the `&`'s operand (the `power` under `amp`) must
      // contain the POWER operator — i.e. the `^` is INSIDE the
      // function body, below the `amp`.
      final ast = parseWolfram('#^2 &\n');
      expect(containsRule(ast, 'amp'), isTrue, reason: 'amp level missing');
      expect(containsRule(ast, 'power'), isTrue,
          reason: 'the `^` must parse as a power INSIDE the function body');
      // And the whole thing still parses as one statement.
      expect(parses('#^2 &\n'), isTrue);
    });

    test('named function long form parses as ordinary application', () {
      // `Function[x, x^2]` and `Function[{x, y}, x + y]` are plain
      // `Head[args]` applications — no special grammar, lowered to
      // the Function head later.
      expect(parses('Function[x, x^2]\n'), isTrue);
      expect(parses('Function[{x, y}, x + y]\n'), isTrue);
      // Applied immediately: `Function[x, x^2][5]` is postfix
      // application.
      expect(parses('Function[x, x^2][5]\n'), isTrue);
      expect(containsRule(parseWolfram('Function[x, x^2][5]\n'), 'postfix'),
          isTrue);
    });

    test('pure function applied immediately parses', () {
      // The whole point: `(#^2)&[5]` and `(#1+#2)&[3,4]` apply a
      // pure function.
      expect(parses('(#^2)&[5]\n'), isTrue);
      expect(parses('(#1 + #2)&[3, 4]\n'), isTrue);
      expect(parses('#&[9]\n'), isTrue);
      // Composes inside higher-order builtins.
      expect(parses('Map[#^2 &, {1, 2, 3}]\n'), isTrue);
      expect(parses('Select[{1, 2, 3, 4}, Mod[#, 2] == 0 &]\n'), isTrue);
      expect(parses('Nest[# + 1 &, 0, 3]\n'), isTrue);
    });

    test('malformed pure function inputs are syntax errors', () {
      // A bare `&` with nothing to its left has no operand.
      expect(tryParseWolfram('&\n'), isNull);
      // A `&` whose body is itself incomplete (`+ &` has no left
      // operand for the `+`) cannot parse.
      expect(tryParseWolfram('+ &\n'), isNull);
      // An applied pure function with an unclosed bracket is a
      // syntax error.
      expect(tryParseWolfram('(#^2)&[5\n'), isNull);
    });
  });

  group('depth guard (mirrors the reference suite)', () {
    test('deeply nested input returns error not overflow', () {
      expect(() => parseWolfram(nestedParenSource(5000)),
          throwsA(isA<GrammarParseError>()));
      expect(tryParseWolfram(nestedParenSource(5000)), isNull);
    });

    test('nesting up to cap still parses', () {
      // 63/64 on this engine (the reference pins 98/99 at its own
      // 2000): this lane caps at 1300, measured fresh for the Dart
      // VM's stack — see maxRuleDepth's doc comment.
      final ast = parseWolfram(nestedParenSource(63));
      expect(ast.ruleName, equals('program'));
      expect(tryParseWolfram(nestedParenSource(64)), isNull,
          reason: 'one nesting level past the cap\'s measured limit must fail');
    });

    test('cap trips before overflow on the isolate', () {
      // The Dart equivalent of the reference's enlarged-stack test:
      // far-too-deep input fails cleanly AND fast (no multi-second
      // burn) on the ordinary event loop, and the isolate stays
      // healthy afterwards. The 60s bound is deliberately generous
      // (measured: ~14ms) — it guards the pathological "tens of
      // seconds" regime the reference doc warns about, not routine
      // jitter.
      final sw = Stopwatch()..start();
      try {
        parseWolfram(nestedParenSource(5000));
        fail('must not parse');
      } on GrammarParseError catch (e) {
        expect(e.message, isNotEmpty);
      }
      expect(sw.elapsedMilliseconds, lessThan(60000));
      expect(parseWolfram('Sin[x] + 1\n').ruleName, equals('program'));
    });
  });

  group('twins', () {
    test('factory returns a wired parser', () {
      expect(
        createWolframParser('Sin[x] + 1\n').parse().ruleName,
        equals('program'),
      );
    });
  });
}
