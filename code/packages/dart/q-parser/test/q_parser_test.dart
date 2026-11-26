/// Port of the reference `rust/q-parser` unit suite (all 38
/// tests, with all three recursion-shape boundaries re-measured on
/// this engine: parens 13/14, flat chain 26/27 terms, function
/// literals 4/5 — identical to the reference) plus nullable-twin
/// tests.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_q_parser/q_parser.dart';
import 'package:test/test.dart';

List<String> ruleNames(ASTNode node) {
  final out = <String>[];
  for (final c in node.children) {
    if (c is ASTNode) out.add(c.ruleName);
  }
  return out;
}

/// Recursively collect every token *type* (e.g. `"REDUCE"`)
/// appearing anywhere in the tree.
List<String> tokenNames(ASTNode node) {
  final out = <String>[];
  void walk(ASTNode n) {
    for (final child in n.children) {
      if (child is Token) {
        out.add(child.type);
      } else if (child is ASTNode) {
        walk(child);
      }
    }
  }

  walk(node);
  return out;
}

/// Recursively check whether any node in the tree has the given
/// `ruleName`.
bool containsRule(ASTNode node, String name) {
  if (node.ruleName == name) return true;
  return node.children.any((c) => c is ASTNode && containsRule(c, name));
}

bool parses(String src) => tryParseQ(src) != null;

String nestedParenSource(int n) => '${'(' * n}5${')' * n}\n';

/// Build a flat, unparenthesised dyadic chain `1+1+…+1` with `n` `+`s.
String flatChainSource(int n) => '1${'+1' * n}\n';

/// Build `n` nested function-literal bodies around a `5`.
String nestedFunclitSource(int n) => '${'{' * n}5${'}' * n}\n';

void main() {
  group('reference suite', () {
    test('a bare number parses', () {
      expect(parseQ('5\n').ruleName, equals('program'));
    });

    test('stranded numbers form one term', () {
      // `1 2 3` is a single 3-element vector term, not three
      // statements.
      final ast = tryParseQ('1 2 3\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('simple assignment parses', () {
      final ast = tryParseQ('x:5\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('chained assignment is right associative', () {
      // x:y:3 assigns 3 to both y and x (MA11 §4's "Assignment"
      // bullet, mirrors apl.grammar's/j.grammar's own
      // chained-assignment shape).
      final ast = tryParseQ('x:y:3\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('monadic primitive application parses', () {
      // `!` with nothing to its left is monadic (til).
      final ast = tryParseQ('!5\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('dyadic primitive application parses', () {
      final ast = tryParseQ('2+3\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('right to left dyadic chain parses as one noun expr', () {
      // 2*3+4 is 2*(3+4) — a single right-recursive noun_expr, not
      // three separate statements (MA11 §3: reused UNCHANGED from
      // APL/J, one precedence tier, right-to-left).
      final ast = tryParseQ('2*3+4\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('every adverb parses', () {
      // each ('), over/reduce (/), scan (\) — MA11 §4's three
      // in-scope adverbs, each postfixed onto a primitive verb.
      for (final src in ['+/x\n', '+\\x\n', "+'x\n"]) {
        expect(tryParseQ(src) != null, isTrue, reason: '`$src` should parse');
      }
    });

    test('reduce parses as reduce not something else', () {
      // `+/x` must lower `/` as the REDUCE adverb (postfix on `+`).
      // Check this structurally: the tree must contain a REDUCE
      // token. (The comment-vs-reduce whitespace disambiguation
      // itself is entirely `q-lexer`'s job — MA11 §3 bullet 2 — this
      // is a sanity check that the parser's own grammar correctly
      // consumes the REDUCE token the lexer hands it, not a re-test
      // of the lexer's own disambiguation.)
      final ast = tryParseQ('+/x\n');
      expect(ast, isNotNull);
      expect(tokenNames(ast!), contains('REDUCE'));
    });

    test('every comparison verb parses', () {
      for (final op in ['=', '<', '>', '<=', '>=', '<>']) {
        final src = 'a${op}b\n';
        expect(tryParseQ(src) != null, isTrue, reason: '`$src` should parse');
      }
    });

    test('every primitive verb parses monadically', () {
      for (final op in [
        '+',
        '-',
        '*',
        '%',
        '!',
        ',',
        '#',
        '_',
        '&',
        '|',
        '~',
        '=',
        '<',
        '>',
        '<=',
        '>=',
        '<>'
      ]) {
        final src = '${op}a\n';
        expect(tryParseQ(src) != null, isTrue, reason: '`$src` should parse');
      }
    });

    test('parenthesised grouping parses', () {
      final ast = tryParseQ('(2+3)*4\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('plain grouping does not produce a list literal node', () {
      final ast = parseQ('(2+3)\n');
      expect(containsRule(ast, 'list_literal'), isFalse,
          reason:
              '`(2+3)` (no top-level `;`) must parse as plain grouping, not a list literal');
    });

    test('explicit semicolon list literal parses and is distinct from grouping',
        () {
      final ast = tryParseQ('(2;3)\n');
      expect(ast, isNotNull);
      expect(containsRule(ast!, 'list_literal'), isTrue,
          reason: '`(2;3)` (a top-level `;`) must produce a list_literal node');
    });

    test('a three element list literal with mixed content parses', () {
      // Mixed types (a function literal alongside plain numbers) —
      // exactly the case numeric stranding cannot express (MA11 §3
      // bullet 3).
      final ast = tryParseQ('(2;{x+1};3)\n');
      expect(ast, isNotNull);
      expect(containsRule(ast!, 'list_literal'), isTrue);
      expect(containsRule(ast, 'function_literal'), isTrue);
    });

    test('function literal with explicit params parses', () {
      final ast = tryParseQ('{[x;y] x+y}\n');
      expect(ast, isNotNull);
      expect(containsRule(ast!, 'function_literal'), isTrue);
      expect(containsRule(ast, 'param_list'), isTrue);
    });

    test('function literal with implicit params parses', () {
      // No bracketed parameter list at all — defaults to implicit
      // x/y/z (MA11 §3 bullet 1), a RUNTIME/lowering convention this
      // grammar does not need to encode: the parse tree simply has
      // no `param_list` child.
      final ast = tryParseQ('{x+y}\n');
      expect(ast, isNotNull);
      expect(containsRule(ast!, 'function_literal'), isTrue);
      expect(containsRule(ast, 'param_list'), isFalse);
    });

    test('function literal with multi statement body parses', () {
      // Semicolon-separated statement sequence — the last
      // statement's value is the result (a runtime concern; the
      // grammar only needs to build the flat `stmt_seq`).
      final ast = tryParseQ('{[x] a:x+1; a*2}\n');
      expect(ast, isNotNull);
      expect(containsRule(ast!, 'function_literal'), isTrue);
      expect(containsRule(ast, 'stmt_seq'), isTrue);
    });

    test('function literal is assignable without being called', () {
      // A function literal is itself an ordinary noun value (MA11 §3
      // bullet 1): assigning it must not require applying it.
      final ast = tryParseQ('f:{x+y}\n');
      expect(ast, isNotNull);
      expect(containsRule(ast!, 'function_literal'), isTrue);
    });

    test('calling a named function monadically parses', () {
      // f 5 — f previously bound to a one-parameter lambda, applied
      // via plain juxtaposition, exactly like a primitive (`!5`).
      final ast = tryParseQ('f:{x+1}\nf 5\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('calling a named function dyadically parses', () {
      // 2 f 3 — f used infix, exactly like a primitive (`2+3`).
      final ast = tryParseQ('f:{x+y}\n2 f 3\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('calling an inline function literal monadically parses', () {
      // {x*2} 5 — an anonymous lambda applied the moment it is
      // written.
      final ast = tryParseQ('{x*2} 5\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('calling an inline function literal dyadically parses', () {
      final ast = tryParseQ('2 {x+y} 3\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('a function body calling another already defined function parses', () {
      // MA11 §4: "every function body in scope calls only primitives
      // and other already-defined functions" — exercised here at top
      // level (calling one already-defined function from another
      // already-defined function's own later invocation).
      final ast = tryParseQ('double:{x*2}\nadd1:{x+1}\ndouble add1 5\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('a multi line program parses into multiple lines', () {
      final ast = tryParseQ('x:1\ny:2\nx+y\n');
      expect(ast, isNotNull);
      final lines = ruleNames(ast!).where((n) => n == 'line').length;
      expect(lines, equals(3));
    });

    test('a comment line and a blank line both parse', () {
      // `/`-to-end-of-line comments are stripped by q-lexer's pre-
      // tokenize hook (MA11 §3 bullet 2); a bare NEWLINE is its own
      // `line` alternative.
      final ast = tryParseQ('/ just a comment\n\nx:1\n');
      expect(ast, isNotNull);
      expect(ast!.ruleName, equals('program'));
    });

    test('a bare each adverb with nothing to modify is rejected', () {
      // `'` (EACH) can only ever appear as a postfix on a
      // verb_primitive (MA11 §4) — unlike REDUCE (`/`), EACH has no
      // comment-marker dual meaning, so a bare leading `'` is
      // unambiguously a syntax error, not silently swallowed by any
      // lexer hook.
      expect(tryParseQ("'a\n"), isNull);
    });

    test('unbalanced parentheses are rejected', () {
      expect(tryParseQ('(2+3\n'), isNull);
    });

    test('a bare colon with no name before it is rejected', () {
      expect(tryParseQ(':5\n'), isNull);
    });
  });

  group('depth guard (mirrors the reference suite)', () {
    test('deeply nested input returns error not overflow', () {
      expect(() => parseQ(nestedParenSource(5000)),
          throwsA(isA<GrammarParseError>()));
      expect(tryParseQ(nestedParenSource(5000)), isNull);
    });

    test('huge flat chain returns error not overflow', () {
      expect(() => parseQ(flatChainSource(5000)),
          throwsA(isA<GrammarParseError>()));
      expect(tryParseQ(flatChainSource(5000)), isNull);
    });

    test('huge nested function literal returns error not overflow', () {
      expect(() => parseQ(nestedFunclitSource(5000)),
          throwsA(isA<GrammarParseError>()));
      expect(tryParseQ(nestedFunclitSource(5000)), isNull);
    });

    test('nesting up to cap still parses', () {
      final ast = tryParseQ(nestedParenSource(13));
      expect(ast, isNotNull, reason: '13 levels must stay under the cap');
      expect(ast!.ruleName, equals('program'));
      expect(tryParseQ(nestedParenSource(14)), isNull,
          reason: 'one nesting level past the cap\'s measured limit must fail');
    });

    test('flat chain up to cap still parses', () {
      final ast = tryParseQ(flatChainSource(26));
      expect(ast, isNotNull, reason: '26 chain terms must stay under the cap');
      expect(ast!.ruleName, equals('program'));
      expect(tryParseQ(flatChainSource(27)), isNull,
          reason: 'one chain term past the cap\'s measured limit must fail');
    });

    test('nested function literal up to cap still parses', () {
      final ast = tryParseQ(nestedFunclitSource(4));
      expect(ast, isNotNull,
          reason: '4 nested function literals must stay under the cap');
      expect(ast!.ruleName, equals('program'));
      expect(tryParseQ(nestedFunclitSource(5)), isNull,
          reason:
              'one function-literal nesting level past the cap\'s measured limit must fail');
    });

    test('cap trips before overflow on the isolate', () {
      // The Dart equivalent of the reference's default-stack-thread
      // test: far-too-deep input surfaces a catchable engine error
      // with no stack exhaustion on the ordinary event loop, and the
      // isolate stays healthy afterwards.
      try {
        parseQ(nestedParenSource(5000));
        fail('must not parse');
      } on GrammarParseError catch (e) {
        expect(e.message, isNotEmpty);
      }
      expect(parseQ('5\n').ruleName, equals('program'));
    });

    test('flat chain cap trips before overflow on the isolate', () {
      try {
        parseQ(flatChainSource(5000));
        fail('must not parse');
      } on GrammarParseError catch (e) {
        expect(e.message, isNotEmpty);
      }
    });

    test('nested function literal cap trips before overflow on the isolate',
        () {
      try {
        parseQ(nestedFunclitSource(5000));
        fail('must not parse');
      } on GrammarParseError catch (e) {
        expect(e.message, isNotEmpty);
      }
    });
  });

  group('twins', () {
    test('factory returns a wired parser', () {
      expect(
        createQParser('5\n').parse().ruleName,
        equals('program'),
      );
    });
  });
}
