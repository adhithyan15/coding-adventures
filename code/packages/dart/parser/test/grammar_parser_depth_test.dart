/// Tests for the depth limits (issue #22210): the rule-depth limit is on by
/// default, a refusal is fatal and sticky (no alternative, optional,
/// repetition, lookahead or memo entry gets past it), left-recursive growth
/// and memo replays are bounded by the same budget, and callers can lower or
/// raise the limit but never turn it off.
library;

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:test/test.dart';

void main() {
  Token tok(String type, String value, [int line = 1, int column = 1]) {
    return Token(type: type, value: value, line: line, column: column);
  }

  Token eof([int line = 1, int column = 1]) {
    return Token(type: 'EOF', value: '', line: line, column: column);
  }

  ParserGrammar grammar(String source) => parseParserGrammar(source);

  /// [depth] nested parens around `1`, then EOF.
  List<Token> nested(int depth) => [
        for (var i = 0; i < depth; i++) tok('LPAREN', '('),
        tok('NUMBER', '1'),
        for (var i = 0; i < depth; i++) tok('RPAREN', ')'),
        eof(),
      ];

  /// `1 + 1 + ... + 1` with [terms] terms, then EOF.
  List<Token> chain(int terms) => [
        tok('NUMBER', '1'),
        for (var i = 1; i < terms; i++) ...[
          tok('PLUS', '+'),
          tok('NUMBER', '1'),
        ],
        eof(),
      ];

  /// One rule per parenthesis: `nested(n)` opens n + 1 rules.
  final nestedGrammar = grammar('expr = LPAREN expr RPAREN | NUMBER ;');

  /// Left-recursive: `chain(n)` grows a tree n nodes tall without recursing.
  final sumGrammar = grammar('sum = sum PLUS NUMBER | NUMBER ;');

  /// Height of [node] in nodes (a leaf rule is 1), computed without
  /// recursion so it works on any tree.
  int heightOf(ASTNode node) {
    var tallest = 0;
    final stack = <(ASTNode, int)>[(node, 1)];
    while (stack.isNotEmpty) {
      final (current, level) = stack.removeLast();
      if (level > tallest) {
        tallest = level;
      }
      for (final child in current.children) {
        if (child is ASTNode) {
          stack.add((child, level + 1));
        }
      }
    }
    return tallest;
  }

  Matcher refusedWith(int maxDepth, GrammarDepthLimit limit) => throwsA(
        isA<GrammarDepthExceededError>()
            .having((e) => e.message, 'message',
                equals('$depthExceededMessage ($maxDepth)'))
            .having((e) => e.maxDepth, 'maxDepth', maxDepth)
            .having((e) => e.limit, 'limit', limit)
            .having((e) => e.depthExceeded, 'depthExceeded', isTrue),
      );

  group('the limit is on by default', () {
    test('a parser with no options enforces defaultMaxDepth', () {
      expect(GrammarParser(nested(1), nestedGrammar).maxDepth,
          equals(defaultMaxDepth));
      expect(
        GrammarParser(nested(1), nestedGrammar,
                options: const GrammarParserOptions())
            .maxDepth,
        equals(defaultMaxDepth),
      );
    });

    test('the constants are consistent', () {
      expect(defaultMaxDepth, equals(256));
      expect(defaultMaxDepth, lessThanOrEqualTo(maxDepthCeiling));
      expect(maxFrameDepth, greaterThanOrEqualTo(defaultMaxDepth));
      expect(ruleFrameCost, greaterThan(0));
    });

    test('very deep nesting is a typed depth error, not a stack overflow', () {
      // 100,000 levels is far past the stack: without the limit this throws
      // StackOverflowError.
      expect(
        () => GrammarParser(nested(100000), nestedGrammar).parse(),
        refusedWith(defaultMaxDepth, GrammarDepthLimit.ruleDepth),
      );
    });

    test('deep nesting through many elements per rule hits the frame limit',
        () {
      // 60 nested groups per rule level: each level costs far more stack than
      // one rule, so the frame limit stops it long before 256 rules.
      final groups = '${'( ' * 60}expr${' )' * 60}';
      final wide = grammar('expr = LPAREN $groups RPAREN | NUMBER ;');
      expect(
        () => GrammarParser(nested(20000), wide).parse(),
        refusedWith(defaultMaxDepth, GrammarDepthLimit.frameDepth),
      );
    });

    test('input just under the default parses, one more level is refused', () {
      // nested(255) opens 256 rules: exactly the default.
      final ast = GrammarParser(nested(255), nestedGrammar).parse();
      expect(heightOf(ast), equals(256));
      expect(
        () => GrammarParser(nested(256), nestedGrammar).parse(),
        refusedWith(defaultMaxDepth, GrammarDepthLimit.ruleDepth),
      );
    });

    test('the refusal names the token where the descent stopped', () {
      try {
        GrammarParser(
          [
            for (var i = 0; i < 300; i++) tok('LPAREN', '(', 1, i + 1),
            tok('NUMBER', '1', 1, 301),
            eof(1, 302),
          ],
          nestedGrammar,
        ).parse();
        fail('expected GrammarDepthExceededError');
      } on GrammarDepthExceededError catch (e) {
        // Rule 257 would have started at the 257th "(".
        expect(e.token?.column, equals(257));
        expect(e.toString(),
            equals('Parse error at 1:257: $depthExceededMessage (256)'));
      }
    });
  });

  group('explicit limits', () {
    test('a lower explicit limit overrides the default', () {
      final parser = GrammarParser(nested(9), nestedGrammar,
          options: const GrammarParserOptions(maxDepth: 10));
      expect(parser.maxDepth, equals(10));
      expect(parser.parse().ruleName, equals('expr'));
      expect(
        () => GrammarParser(nested(10), nestedGrammar,
                options: const GrammarParserOptions(maxDepth: 10))
            .parse(),
        refusedWith(10, GrammarDepthLimit.ruleDepth),
      );
    });

    test('a higher explicit limit admits what the default refuses', () {
      // A left-recursive chain is the tree height, not the stack, so raising
      // maxDepth is what lets a longer one through.
      expect(
        () => GrammarParser(chain(400), sumGrammar).parse(),
        refusedWith(defaultMaxDepth, GrammarDepthLimit.treeHeight),
      );
      final ast = GrammarParser(chain(400), sumGrammar,
              options: const GrammarParserOptions(maxDepth: 512))
          .parse();
      expect(heightOf(ast), equals(400));
    });

    test('raising maxDepth never raises the frame limit', () {
      // The paren grammar spends 8 frame units per rule, so 2,048 units stop
      // it at 256 rules even when 1,024 are allowed.
      expect(
        () => GrammarParser(nested(300), nestedGrammar,
                options: const GrammarParserOptions(maxDepth: maxDepthCeiling))
            .parse(),
        refusedWith(maxDepthCeiling, GrammarDepthLimit.frameDepth),
      );
    });

    test('the entry rule runs at depth zero; a nested rule trips a cap of 1',
        () {
      final flat = GrammarParser(
        [tok('NUMBER', '1'), eof()],
        grammar('value = NUMBER ;'),
        options: const GrammarParserOptions(maxDepth: 1),
      ).parse();
      expect(flat.ruleName, equals('value'));

      expect(
        () => GrammarParser(
          [tok('NUMBER', '1'), eof()],
          grammar('a = b ; b = NUMBER ;'),
          options: const GrammarParserOptions(maxDepth: 1),
        ).parse(),
        refusedWith(1, GrammarDepthLimit.ruleDepth),
      );
    });

    test('the limit cannot be turned off or set out of range', () {
      for (final bad in [0, -1, maxDepthCeiling + 1, 1 << 40]) {
        expect(
          () => GrammarParser(nested(1), nestedGrammar,
              options: GrammarParserOptions(maxDepth: bad)),
          throwsA(isA<RangeError>()),
          reason: 'maxDepth: $bad',
        );
      }
      // The ends of the range are accepted.
      for (final good in [1, maxDepthCeiling]) {
        expect(
          GrammarParser(nested(0), nestedGrammar,
                  options: GrammarParserOptions(maxDepth: good))
              .maxDepth,
          equals(good),
        );
      }
    });

    test('ordinary syntax errors are not depth errors', () {
      try {
        GrammarParser([tok('LPAREN', '('), eof()], nestedGrammar).parse();
        fail('expected GrammarParseError');
      } on GrammarParseError catch (e) {
        expect(e, isNot(isA<GrammarDepthExceededError>()));
        expect(e.depthExceeded, isFalse);
        expect(e.message, isNot(contains('supported limit')));
      }
    });
  });

  group('the refusal is fatal: no backtracking construct gets past it', () {
    // In every grammar below, `deep` trips the limit (maxDepth 10 against 50
    // nested parens) and something else would happily match the whole input.
    // Before the fix, the refusal was an ordinary "no match", so the parse
    // came back as a SUCCESS through the lenient reading.
    const rules = '''
      deep = LPAREN deep RPAREN | NUMBER ;
      lenient = { LPAREN | RPAREN | NUMBER } ;
    ''';
    const options = GrammarParserOptions(maxDepth: 10);

    final constructs = <String, String>{
      'alternation': 'start = deep | lenient ;',
      'optional': 'start = [ deep ] lenient ;',
      'repetition': 'start = { deep } lenient ;',
      'one-or-more': 'start = { deep }+ | lenient ;',
      'separated repetition': 'start = { deep // COMMA } lenient ;',
      'negative lookahead': 'start = ! deep lenient ;',
      'positive lookahead': 'start = & deep lenient | lenient ;',
      'group inside an alternation': 'start = ( deep ) | lenient ;',
    };

    constructs.forEach((name, start) {
      test(name, () {
        final g = grammar('$start $rules');
        // When `deep` simply fails (unbalanced input, no depth involved),
        // the lenient reading takes over and the parse succeeds: that is the
        // reading a depth refusal must not be able to reach.
        final unbalanced = [
          for (var i = 0; i < 3; i++) tok('LPAREN', '('),
          tok('NUMBER', '1'),
          eof(),
        ];
        expect(
          GrammarParser(unbalanced, g, options: options).parse().ruleName,
          equals('start'),
        );
        expect(
          () => GrammarParser(nested(50), g, options: options).parse(),
          refusedWith(10, GrammarDepthLimit.ruleDepth),
        );
      });
    });

    test('a refusal deep inside an enclosing rule fails the whole parse', () {
      // The refusal happens three rules down, under an optional that would
      // otherwise match nothing and let `program` succeed on the rest.
      final g = grammar('''
        program = [ statement ] lenient ;
        statement = expression ;
        expression = deep ;
        $rules
      ''');
      expect(
        () => GrammarParser(nested(50), g, options: options).parse(),
        refusedWith(10, GrammarDepthLimit.ruleDepth),
      );
    });
  });

  group('the refusal is sticky, and memo entries cannot get past it', () {
    test('parse() again on a refused parser throws the same error', () {
      final parser = GrammarParser(nested(500), nestedGrammar);
      Object? first;
      try {
        parser.parse();
      } on GrammarDepthExceededError catch (e) {
        first = e;
      }
      expect(first, isA<GrammarDepthExceededError>());
      Object? second;
      try {
        parser.parse();
      } on GrammarDepthExceededError catch (e) {
        second = e;
      }
      expect(second, same(first));
    });

    test('a fresh parser is unaffected by another parser\'s refusal', () {
      expect(() => GrammarParser(nested(500), nestedGrammar).parse(),
          throwsA(isA<GrammarDepthExceededError>()));
      expect(GrammarParser(nested(5), nestedGrammar).parse().ruleName,
          equals('expr'));
    });

    test('a memo replay deeper than where it was built is height-checked', () {
      // `t` is first parsed at level 2 (under `s`'s first alternative), where
      // its 19-node subtree fits a limit of 20 exactly. That alternative then
      // fails on the missing BANG, and the second alternative reaches `t` at
      // the same position through three more rules, at level 5. The memo
      // replays the finished subtree there without descending, so only the
      // height check stands between it and a 23-node tree.
      final g = grammar('''
        s = t BANG | w ;
        w = v ;
        v = u ;
        u = t ;
        t = LPAREN t RPAREN | NUMBER ;
      ''');
      const options = GrammarParserOptions(maxDepth: 20);
      // Built at level 2 only: 18 nested parens is 19 levels of `t`.
      expect(
        () => GrammarParser(nested(18), g, options: options).parse(),
        refusedWith(20, GrammarDepthLimit.treeHeight),
      );
      // With room for the replay, the same input parses, through `w`.
      final ast = GrammarParser(nested(18), g,
              options: const GrammarParserOptions(maxDepth: 23))
          .parse();
      expect(ast.children.single, isA<ASTNode>());
      expect((ast.children.single as ASTNode).ruleName, equals('w'));
      expect(heightOf(ast), equals(23));
    });
  });

  group('left recursion', () {
    test('growth counts against the same budget', () {
      // The growth loop does not recurse: each iteration wraps the previous
      // result in one more node. The final, failing iteration still replays
      // the seed one level down, so the longest chain is one less than the
      // limit.
      final ast = GrammarParser(chain(255), sumGrammar).parse();
      expect(heightOf(ast), equals(255));
      expect(
        () => GrammarParser(chain(256), sumGrammar).parse(),
        refusedWith(defaultMaxDepth, GrammarDepthLimit.treeHeight),
      );
    });

    test('a very long chain is refused, not grown without bound', () {
      expect(
        () => GrammarParser(chain(100000), sumGrammar).parse(),
        refusedWith(defaultMaxDepth, GrammarDepthLimit.treeHeight),
      );
    });

    test('growth under nesting adds the levels above it', () {
      // `( 1 + 1 + ... )`: the chain grows inside `group`, two levels down.
      final g = grammar('''
        top = group ;
        group = LPAREN sum RPAREN ;
        sum = sum PLUS NUMBER | NUMBER ;
      ''');
      List<Token> input(int terms) => [
            tok('LPAREN', '('),
            ...chain(terms)..removeLast(),
            tok('RPAREN', ')'),
            eof()
          ];
      const options = GrammarParserOptions(maxDepth: 30);
      expect(heightOf(GrammarParser(input(27), g, options: options).parse()),
          equals(29));
      expect(
        () => GrammarParser(input(28), g, options: options).parse(),
        refusedWith(30, GrammarDepthLimit.treeHeight),
      );
    });

    test('every successful parse returns a tree no taller than maxDepth', () {
      for (final limit in [5, 17, 64]) {
        final options = GrammarParserOptions(maxDepth: limit);
        for (var terms = 1; terms <= limit + 2; terms++) {
          try {
            final ast =
                GrammarParser(chain(terms), sumGrammar, options: options)
                    .parse();
            expect(heightOf(ast), lessThanOrEqualTo(limit));
          } on GrammarDepthExceededError {
            expect(terms, greaterThanOrEqualTo(limit));
          }
        }
      }
    });
  });

  group('node positions', () {
    test('come from the first and last token, skipping empty children', () {
      final g = grammar('''
        a = b c d ;
        b = [ COMMA ] ;
        c = NUMBER NUMBER ;
        d = [ COMMA ] ;
      ''');
      final ast = GrammarParser(
        [tok('NUMBER', '1', 2, 3), tok('NUMBER', '2', 4, 5), eof(4, 6)],
        g,
      ).parse();
      expect(ast.startLine, equals(2));
      expect(ast.startColumn, equals(3));
      expect(ast.endLine, equals(4));
      expect(ast.endColumn, equals(5));
      final empty = ast.children.first as ASTNode;
      expect(empty.ruleName, equals('b'));
      expect(empty.startLine, isNull);
      expect(empty.endColumn, isNull);
    });
  });
}
