/// Mirrors of the reference `ruby-parser` unit suite, part 14:
/// operator statements, shifts, and bracket index.
library;

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

import 'ruby_parser_test.dart' as p1;

/// Whether [rule] occurs anywhere under [node].
bool treeContainsRule(ASTNode node, String rule) {
  if (node.ruleName == rule) {
    return true;
  }
  for (final c in node.children) {
    if (c is ASTNode && treeContainsRule(c, rule)) {
      return true;
    }
  }
  return false;
}

void main() {
  group('operator statements', () {
    test('string argument matching an operator lexeme parses correctly', () {
      for (final src in [
        'foo(1, "*")\ndef foo(a, b)\n  puts b\nend\n',
        'foo(1, "**")\ndef foo(a, b)\n  puts b\nend\n',
        'foo(1, "&")\ndef foo(a, b)\n  puts b\nend\n',
        'puts "hello".ljust(8, "*")\n',
      ]) {
        final ast = parseRuby(src);
        p1.assertProgramRoot(ast);
      }
    });

    test('unsupported bitwise operators still split unchanged', () {
      for (final op in ['**', '>>', '^', '&', '|']) {
        final ast = parseRuby('x = 3\nx $op 2\n');
        p1.assertProgramRoot(ast);
        expect(p1.countStatements(ast), equals(3),
            reason: '`x $op 2` is not a supported binary expression here; it '
                'should still split into three statements (unchanged)');
      }
    });
  });

  group('shift', () {
    test('shift operator statement parses as one statement', () {
      final ast = parseRuby('x = 3\nx << 2\n');
      p1.assertProgramRoot(ast);
      expect(p1.countStatements(ast), equals(2),
          reason: '`x = 3` then `x << 2` should be exactly two statements, not '
              'three (a mis-parsed call plus a leftover operand)');
    });

    test('shift binds looser than plus', () {
      // `1 + 2 << 3` should parse as `(1 + 2) << 3`: the
      // outermost node is a `shift` wrapping two `sum` OPERANDS
      // (not raw `factor`s).
      final ast = parseRuby('puts(1 + 2 << 3)');
      final shift = p1.findDescendant(ast, 'shift');
      expect(shift, isNotNull, reason: 'expected shift subnode');
      expect(shift!.children.any((c) => c is Token && c.value == '<<'), isTrue,
          reason: 'shift node carries the << token');
      final sums = [
        for (final c in shift.children)
          if (c is ASTNode && c.ruleName == 'sum') c,
      ];
      expect(sums.length, equals(2),
          reason: 'shift wraps exactly two sum operands');
      expect(
          sums[0].children.any((c) => c is Token && c.type == TokenType.plus),
          isTrue,
          reason: 'the left sum operand still carries the +');
    });

    test('shift binds tighter than comparison', () {
      // `x << 1 == y` should parse as `(x << 1) == y`:
      // `comparison` wraps two `shift` operands (not raw `sum`s)
      // — the left one carries the `<<` token.
      final ast = parseRuby('puts(x << 1 == y)');
      final cmp = p1.findDescendant(ast, 'comparison');
      expect(cmp, isNotNull, reason: 'expected comparison subnode');
      final shifts = [
        for (final c in cmp!.children)
          if (c is ASTNode && c.ruleName == 'shift') c,
      ];
      expect(shifts.length, equals(2),
          reason: 'comparison wraps exactly two shift operands');
      expect(
          shifts[0].children.any((c) => c is Token && c.value == '<<'), isTrue,
          reason: 'the left shift operand carries the <<');
    });
  });

  group('bracket index', () {
    test('bracket index read parses as one statement', () {
      // Before the fix, `x = g[1]` silently split into TWO
      // statements (`x = g`, then a dangling, unparsed `[1]`). It
      // must now be ONE.
      final ast = parseRuby('x = g[1]\n');
      p1.assertProgramRoot(ast);
      expect(p1.countStatements(ast), equals(1),
          reason:
              '`x = g[1]` must parse as exactly one statement, not split at `[`');
      expect(treeContainsRule(ast, 'index_suffix'), isTrue,
          reason: 'expected an `index_suffix` node somewhere in the tree');
    });

    test('bracket index read in call argument position', () {
      // `puts(a[1])` and the no-paren form `puts a[1]` must both
      // parse as one statement with an `index_suffix` inside the
      // call argument.
      for (final src in ['puts(a[1])\n', 'puts a[1]\n']) {
        final ast = parseRuby(src);
        p1.assertProgramRoot(ast);
        expect(p1.countStatements(ast), equals(1),
            reason: '`$src` should be one statement');
        expect(treeContainsRule(ast, 'index_suffix'), isTrue,
            reason: '`$src` should contain an `index_suffix` node');
      }
    });

    test('bracket index chains', () {
      // `a[1][0]` — `factor`'s postfix repetition applies
      // `index_suffix` more than once, so a chained read parses as
      // one statement too.
      final ast = parseRuby('puts a[1][0]\n');
      p1.assertProgramRoot(ast);
      expect(p1.countStatements(ast), equals(1));
      expect(treeContainsRule(ast, 'index_suffix'), isTrue);
    });

    test('bracket index write parses', () {
      // `a[0] = 9` failed to parse at all before the fix
      // ("Unexpected token: ="). It must now parse as one
      // `index_assignment` statement.
      for (final src in [
        'a[0] = 9\n',
        'h["b"] = 2\n',
        'h[2] = "b"\n',
        'h[:sym] = 1\n'
      ]) {
        final ast = parseRuby(src);
        p1.assertProgramRoot(ast);
        expect(p1.countStatements(ast), equals(1),
            reason: '`$src` should be one statement');
        expect(treeContainsRule(ast, 'index_assignment'), isTrue,
            reason: '`$src` should contain an `index_assignment` node');
      }
    });

    test('bracket index write with chained brackets', () {
      // `a[0][1] = 3` — the FIRST `[0]` belongs to the receiver
      // chain (wrapped in `index_write_receiver_postfix`), the
      // SECOND `[1]` is the write target.
      final ast = parseRuby('a[0][1] = 3\n');
      p1.assertProgramRoot(ast);
      expect(p1.countStatements(ast), equals(1));
      final ia = p1.findDescendant(ast, 'index_assignment');
      expect(ia, isNotNull, reason: 'expected index_assignment subnode');
      expect(treeContainsRule(ia!, 'index_write_receiver_postfix'), isTrue,
          reason:
              'the first bracket should be a receiver postfix, not the write target');
    });

    test('bracket index write with dotted receiver', () {
      // `obj.data[0] = 3` — `.data` is a receiver postfix (a
      // `dot_call` wrapped in `index_write_receiver_postfix`),
      // `[0]` is the write target.
      final ast = parseRuby('obj.data[0] = 3\n');
      p1.assertProgramRoot(ast);
      expect(p1.countStatements(ast), equals(1));
      final ia = p1.findDescendant(ast, 'index_assignment');
      expect(ia, isNotNull, reason: 'expected index_assignment subnode');
      final postfix = p1.findDescendant(ia!, 'index_write_receiver_postfix');
      expect(postfix, isNotNull, reason: 'expected a receiver postfix');
      expect(treeContainsRule(postfix!, 'dot_call'), isTrue,
          reason: 'the receiver postfix should wrap a dot_call');
    });

    test('bracket index write single bracket still has no receiver postfix',
        () {
      // Regression: the ORIGINAL v0-scoped shape (no receiver
      // postfixes at all) must still parse the same way after
      // widening the grammar to admit the (now-optional) postfix
      // chain.
      final ast = parseRuby('a[0] = 9\n');
      p1.assertProgramRoot(ast);
      final ia = p1.findDescendant(ast, 'index_assignment');
      expect(ia, isNotNull, reason: 'expected index_assignment subnode');
      expect(treeContainsRule(ia!, 'index_write_receiver_postfix'), isFalse,
          reason: 'a single-bracket write has no receiver postfixes');
    });

    test('bracket index write is not confused with plain assignment', () {
      // A plain assignment (`x = 1`) must NOT be mis-routed
      // through the new `index_assignment` alternative.
      final ast = parseRuby('x = 1\n');
      p1.assertProgramRoot(ast);
      expect(p1.countStatements(ast), equals(1));
      expect(treeContainsRule(ast, 'index_assignment'), isFalse);
    });
  });
}
